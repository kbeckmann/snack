/*
 * Snack's engine for phone apps. Plain C, for Swift and JNI alike.
 *
 * Text is UTF-8 with an explicit length, never zero-terminated. Actions,
 * events and the configuration are JSON objects. docs/mobile.md describes
 * them, and the rules for threads and memory.
 */
#ifndef SNACK_H
#define SNACK_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The interface this header describes; compare with snack_abi_version(). */
#define SNACK_ABI_VERSION 1u

typedef struct snack_engine snack_engine;

/* What an event is about. Ignore numbers you do not know. */
enum {
    SNACK_EVENT_SESSION = 1,
    SNACK_EVENT_SIDEBAR = 2,
    SNACK_EVENT_CONVERSATION = 3,
    SNACK_EVENT_TRANSCRIPT = 4,
    SNACK_EVENT_MEMBERS = 5,
    SNACK_EVENT_COMPOSER = 6,
    SNACK_EVENT_FIND = 7,
    SNACK_EVENT_NOTIFY = 8,
    SNACK_EVENT_OPEN_URL = 9,
    SNACK_EVENT_COPY = 10,
    SNACK_EVENT_SCROLL = 11,
    SNACK_EVENT_LOG = 12,
    SNACK_EVENT_STOPPED = 13,
    /* Requests: answer each one with snack_reply, even if only to refuse. */
    SNACK_REQUEST_SECRET_GET = 20,
    SNACK_REQUEST_SECRET_SET = 21,
    SNACK_REQUEST_SECRET_DELETE = 22,
    SNACK_REQUEST_LOOKUP_SRV = 23
};

/* Answers for snack_reply. Any other status is a failure; the data may then
 * be a message for the user. */
enum {
    SNACK_REPLY_OK = 0,
    SNACK_REPLY_NOT_FOUND = 1,
    SNACK_REPLY_FAILED = 2
};

/* Results of the functions below. */
enum {
    SNACK_OK = 0,
    SNACK_ERROR_ARGUMENT = -1, /* a pointer is missing */
    SNACK_ERROR_ENCODING = -2, /* not UTF-8 or not JSON */
    SNACK_ERROR_ACTION = -3,   /* unknown action, or a field is missing */
    SNACK_ERROR_STOPPED = -4,  /* the engine has ended */
    SNACK_ERROR_THREAD = -5,   /* not allowed on the engine's thread */
    SNACK_ERROR_REQUEST = -6   /* no such request, or it was answered */
};

/* Called on any thread. `data` is only valid during the call. */
typedef void (*snack_callback)(void *context, int32_t kind, const uint8_t *data, size_t length);

uint32_t snack_abi_version(void);

/* Starts the engine; one can run at a time. Returns NULL after an error and
 * stores a message in `error`, unless that is NULL. */
snack_engine *snack_start(const uint8_t *config, size_t length, snack_callback callback, void *context,
                          uint8_t **error, size_t *error_length);

/* Queues an action. Never waits. */
int32_t snack_send(const snack_engine *engine, const uint8_t *action, size_t length);

/* Answers a request event. */
int32_t snack_reply(const snack_engine *engine, uint64_t request, int32_t status, const uint8_t *data, size_t length);

/* Asks the engine to save and disconnect. SNACK_EVENT_STOPPED follows. */
int32_t snack_stop(const snack_engine *engine);

/* Stops, waits (up to some seconds) and frees. No callback runs afterwards.
 * Never call it inside the callback, nor while holding what it waits for. */
int32_t snack_free(snack_engine *engine);

/* Frees an error message from snack_start. */
void snack_bytes_free(uint8_t *data, size_t length);

#ifdef __cplusplus
}
#endif

#endif
