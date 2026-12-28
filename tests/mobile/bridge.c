/*
 * Drives the engine through its C interface, as a phone app does: in a new
 * folder, with secrets in memory, and without any network login (the account
 * is on example.org's reserved ".invalid" sibling, which never resolves).
 * Run by scripts/check-mobile.sh.
 */
#include "snack.h"

#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(what) do { if (!(what)) { fprintf(stderr, "%s:%d: failed: %s\n", __FILE__, __LINE__, #what); exit(1); } } while (0)
#define KINDS 32
#define ACCOUNT "me@chat.invalid"

struct app {
    pthread_mutex_t lock;
    pthread_cond_t changed;
    snack_engine *engine;
    char *last[KINDS];
    unsigned count[KINDS];
    char secret[64];
    bool freed;
    bool answer_late;
    int free_inside;
    atomic_uint calls;
};

static uint64_t request_of(const char *text) {
    const char *at = strstr(text, "\"request\":");
    CHECK(at);
    return strtoull(at + 10, NULL, 10);
}

static void on_event(void *context, int32_t kind, const uint8_t *data, size_t length) {
    struct app *app = context;
    char *text = malloc(length + 1);
    memcpy(text, data, length);
    text[length] = 0;
    atomic_fetch_add(&app->calls, 1);

    pthread_mutex_lock(&app->lock);
    CHECK(!app->freed);
    CHECK(kind > 0 && kind < KINDS);
    /* The first events can arrive before snack_start returns. */
    while (!app->engine) pthread_cond_wait(&app->changed, &app->lock);
    snack_engine *engine = app->engine;
    char secret[64];
    strcpy(secret, app->secret);
    bool late = app->answer_late;
    pthread_mutex_unlock(&app->lock);

    if (kind == SNACK_REQUEST_SECRET_GET) {
        uint64_t request = request_of(text);
        CHECK(strstr(text, ACCOUNT));
        int32_t status = secret[0] ? SNACK_REPLY_OK : SNACK_REPLY_NOT_FOUND;
        CHECK(snack_reply(engine, request, status, (const uint8_t *)secret, strlen(secret)) == SNACK_OK);
        CHECK(snack_reply(engine, request, status, NULL, 0) == SNACK_ERROR_REQUEST);
    } else if (kind == SNACK_REQUEST_SECRET_SET || kind == SNACK_REQUEST_SECRET_DELETE) {
        pthread_mutex_lock(&app->lock);
        app->secret[0] = 0;
        pthread_mutex_unlock(&app->lock);
        CHECK(snack_reply(engine, request_of(text), SNACK_REPLY_OK, NULL, 0) == SNACK_OK);
    } else if (kind == SNACK_REQUEST_LOOKUP_SRV && !late) {
        CHECK(strstr(text, "_xmpp-client._tcp.chat.invalid."));
        /* "." says that the service does not exist, so nothing is contacted. */
        const char *none = "[{\"host\":\".\",\"port\":0,\"priority\":0,\"weight\":0}]";
        CHECK(snack_reply(engine, request_of(text), SNACK_REPLY_OK, (const uint8_t *)none, strlen(none)) == SNACK_OK);
    } else if (kind == SNACK_EVENT_SIDEBAR) {
        /* Freed here, the engine would wait for itself. */
        int result = snack_free(engine);
        pthread_mutex_lock(&app->lock);
        app->free_inside = result;
        pthread_mutex_unlock(&app->lock);
    }

    pthread_mutex_lock(&app->lock);
    free(app->last[kind]);
    app->last[kind] = text;
    app->count[kind]++;
    pthread_cond_broadcast(&app->changed);
    pthread_mutex_unlock(&app->lock);
}

/* Waits until the last event of a kind contains `part`. */
static void expect(struct app *app, int kind, const char *part) {
    struct timespec until;
    clock_gettime(CLOCK_REALTIME, &until);
    until.tv_sec += 15;
    pthread_mutex_lock(&app->lock);
    while (!app->last[kind] || !strstr(app->last[kind], part)) {
        if (pthread_cond_timedwait(&app->changed, &app->lock, &until)) {
            fprintf(stderr, "no event %d with %s; last: %s\n", kind, part, app->last[kind] ? app->last[kind] : "none");
            exit(1);
        }
    }
    pthread_mutex_unlock(&app->lock);
}

static unsigned count(struct app *app, int kind) {
    pthread_mutex_lock(&app->lock);
    unsigned count = app->count[kind];
    pthread_mutex_unlock(&app->lock);
    return count;
}

static int32_t act(struct app *app, const char *action) {
    return snack_send(app->engine, (const uint8_t *)action, strlen(action));
}

static void start(struct app *app, const char *folder) {
    memset(app, 0, sizeof *app);
    pthread_mutex_init(&app->lock, NULL);
    pthread_cond_init(&app->changed, NULL);
    char config[2048];
    snprintf(config, sizeof config, "{\"data_dir\":\"%s/data\",\"cache_dir\":\"%s/cache\",\"log\":\"debug\"}", folder, folder);
    uint8_t *error = NULL;
    size_t length = 0;
    snack_engine *engine = snack_start((const uint8_t *)config, strlen(config), on_event, app, &error, &length);
    if (!engine) { fprintf(stderr, "%.*s\n", (int)length, error); exit(1); }
    pthread_mutex_lock(&app->lock);
    app->engine = engine;
    pthread_cond_broadcast(&app->changed);
    pthread_mutex_unlock(&app->lock);
}

static void finish(struct app *app) {
    CHECK(snack_free(app->engine) == SNACK_OK);
    pthread_mutex_lock(&app->lock);
    app->freed = true;
    CHECK(app->count[SNACK_EVENT_STOPPED] == 1);
    CHECK(strstr(app->last[SNACK_EVENT_STOPPED], "\"error\":null"));
    pthread_mutex_unlock(&app->lock);
    unsigned calls = atomic_load(&app->calls);
    usleep(100 * 1000);
    CHECK(atomic_load(&app->calls) == calls);
    for (int kind = 0; kind < KINDS; kind++) free(app->last[kind]);
}

static void refuse(const char *config, snack_callback callback) {
    uint8_t *error = NULL;
    size_t length = 0;
    CHECK(!snack_start((const uint8_t *)config, config ? strlen(config) : 0, callback, NULL, &error, &length));
    CHECK(error && length > 0);
    snack_bytes_free(error, length);
    CHECK(!snack_start((const uint8_t *)config, config ? strlen(config) : 0, callback, NULL, NULL, NULL));
}

static void *hammer(void *context) {
    struct app *app = context;
    for (int i = 0; i < 2000; i++) {
        CHECK(act(app, "{\"a\":\"covered\",\"covered\":true}") == SNACK_OK);
        CHECK(act(app, "{\"a\":\"covered\",\"covered\":false}") == SNACK_OK);
        CHECK(act(app, "{\"a\":\"scrolled\",\"view\":1,\"bottom\":false,\"top\":true}") == SNACK_OK);
        CHECK(act(app, "{\"a\":\"compose\",\"view\":9,\"seq\":1,\"text\":\"\\ud83d\\udc4b\",\"cursor\":77}") == SNACK_OK);
        CHECK(snack_reply(app->engine, 1u << 30, SNACK_REPLY_OK, NULL, 0) == SNACK_ERROR_REQUEST);
    }
    return NULL;
}

int main(int argc, char **argv) {
    CHECK(argc == 2);
    CHECK(snack_abi_version() == SNACK_ABI_VERSION);

    refuse(NULL, on_event);
    refuse("{", on_event);
    refuse("{\"data_dir\":\"relative\",\"cache_dir\":\"/tmp\"}", on_event);
    refuse("{\"data_dir\":\"/tmp\",\"cache_dir\":\"/tmp\"}", NULL);
    CHECK(snack_send(NULL, NULL, 0) == SNACK_ERROR_ARGUMENT);
    CHECK(snack_stop(NULL) == SNACK_ERROR_ARGUMENT);
    CHECK(snack_free(NULL) == SNACK_ERROR_ARGUMENT);
    snack_bytes_free(NULL, 0);

    struct app app;
    start(&app, argv[1]);
    expect(&app, SNACK_EVENT_SESSION, "\"phase\":\"login\"");
    expect(&app, SNACK_EVENT_CONVERSATION, "\"kind\":\"none\"");
    pthread_mutex_lock(&app.lock);
    CHECK(app.free_inside == SNACK_ERROR_THREAD);
    pthread_mutex_unlock(&app.lock);
    refuse("{\"data_dir\":\"/tmp\",\"cache_dir\":\"/tmp\"}", on_event); /* only one at a time */

    CHECK(act(&app, "") == SNACK_ERROR_ENCODING);
    CHECK(act(&app, "{\"a\":\"select\",}") == SNACK_ERROR_ENCODING);
    CHECK(act(&app, "\xff\xfe") == SNACK_ERROR_ENCODING);
    CHECK(act(&app, "[]") == SNACK_ERROR_ACTION);
    CHECK(act(&app, "{\"a\":\"no such action\"}") == SNACK_ERROR_ACTION);
    CHECK(act(&app, "{\"a\":\"select\"}") == SNACK_ERROR_ACTION);
    CHECK(act(&app, "{\"a\":\"select\",\"jid\":5}") == SNACK_ERROR_ACTION);
    CHECK(snack_send(app.engine, NULL, 5) == SNACK_ERROR_ARGUMENT);

    /* Logins that fail at once, and one that finds no service. */
    CHECK(act(&app, "{\"a\":\"login\",\"jid\":\"\",\"password\":\"\",\"remember\":false}") == SNACK_OK);
    expect(&app, SNACK_EVENT_SESSION, "required");
    CHECK(act(&app, "{\"a\":\"login\",\"jid\":\"" ACCOUNT "\",\"password\":\"hunter two\",\"remember\":true}") == SNACK_OK);
    expect(&app, SNACK_EVENT_SESSION, "explicitly unavailable");
    expect(&app, SNACK_EVENT_SESSION, "\"phase\":\"login\"");
    expect(&app, SNACK_EVENT_LOG, "\"level\"");
    CHECK(count(&app, SNACK_REQUEST_LOOKUP_SRV) == 1);
    pthread_mutex_lock(&app.lock);
    for (int kind = 0; kind < KINDS; kind++) CHECK(!app.last[kind] || !strstr(app.last[kind], "hunter two"));
    pthread_mutex_unlock(&app.lock);

    /* Cancelling while the app has not answered the lookup. */
    pthread_mutex_lock(&app.lock);
    app.answer_late = true;
    pthread_mutex_unlock(&app.lock);
    CHECK(act(&app, "{\"a\":\"login\",\"jid\":\"" ACCOUNT "\",\"password\":\"x\",\"remember\":false}") == SNACK_OK);
    expect(&app, SNACK_EVENT_SESSION, "\"phase\":\"connecting\"");
    CHECK(act(&app, "{\"a\":\"background\"}") == SNACK_OK);
    CHECK(act(&app, "{\"a\":\"pause\"}") == SNACK_OK);
    CHECK(act(&app, "{\"a\":\"foreground\",\"away_ms\":60000}") == SNACK_OK);
    CHECK(act(&app, "{\"a\":\"network\"}") == SNACK_OK);
    CHECK(act(&app, "{\"a\":\"cancel_login\"}") == SNACK_OK);
    expect(&app, SNACK_EVENT_SESSION, "\"phase\":\"login\"");

    pthread_t threads[4];
    for (int i = 0; i < 4; i++) CHECK(!pthread_create(&threads[i], NULL, hammer, &app));
    for (int i = 0; i < 4; i++) pthread_join(threads[i], NULL);
    unsigned sessions = count(&app, SNACK_EVENT_SESSION);
    CHECK(act(&app, "{\"a\":\"time_zone\"}") == SNACK_OK);
    CHECK(act(&app, "{\"a\":\"low_memory\"}") == SNACK_OK);
    CHECK(act(&app, "{\"a\":\"resync\"}") == SNACK_OK);
    for (int i = 0; i < 100 && count(&app, SNACK_EVENT_SESSION) == sessions; i++) usleep(20 * 1000);
    CHECK(count(&app, SNACK_EVENT_SESSION) == sessions + 1);

    /* Stopping by itself, then freeing. */
    CHECK(snack_stop(app.engine) == SNACK_OK);
    expect(&app, SNACK_EVENT_STOPPED, "error");
    CHECK(act(&app, "{\"a\":\"resync\"}") == SNACK_ERROR_STOPPED);
    finish(&app);

    /* A remembered login asks for its secret when the engine starts again. */
    char path[1024];
    snprintf(path, sizeof path, "%s/data/config.toml", argv[1]);
    struct stat info;
    CHECK(!stat(path, &info) && (info.st_mode & 0777) == 0600);
    FILE *file = fopen(path, "w");
    fputs("jid = \"" ACCOUNT "\"\n", file);
    fclose(file);
    start(&app, argv[1]);
    expect(&app, SNACK_REQUEST_SECRET_GET, "snack");
    expect(&app, SNACK_EVENT_SESSION, "\"saved\":true");
    CHECK(act(&app, "{\"a\":\"forget_login\"}") == SNACK_OK);
    expect(&app, SNACK_REQUEST_SECRET_DELETE, ACCOUNT);
    expect(&app, SNACK_EVENT_SESSION, "\"saved\":false");
    /* Freeing without stopping first. */
    finish(&app);

    /* Settings that cannot be read are kept, and can be replaced. */
    file = fopen(path, "w");
    fputs("this is not = = toml", file);
    fclose(file);
    start(&app, argv[1]);
    expect(&app, SNACK_EVENT_SESSION, "\"blocked\":true");
    CHECK(act(&app, "{\"a\":\"recover_config\"}") == SNACK_OK);
    expect(&app, SNACK_EVENT_SESSION, "\"blocked\":false");
    finish(&app);

    /* Quick starts and stops, for leaks and races. */
    for (int i = 0; i < 20; i++) { start(&app, argv[1]); finish(&app); }
    puts("C interface: ok");
    return 0;
}
