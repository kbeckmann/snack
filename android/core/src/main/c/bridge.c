/*
 * The engine's C interface (include/snack.h) for the JVM. Only this file knows
 * JNI. Text crosses as byte arrays: JNI's own strings are not real UTF-8.
 *
 * Java promises (see Engine.kt): a handle is used only between start and free,
 * and free is not called inside the callback.
 */
#include "snack.h"

#include <jni.h>
#include <limits.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>

#define CLASS "org/snack/snack/engine/Native"
#define RECEIVER "org/snack/snack/engine/Native$Receiver"

/* A handle in Java: the engine, and who hears from it. */
struct bridge {
    snack_engine *engine;
    jobject receiver; /* global */
};

static JavaVM *vm;
static jclass receiver_class; /* global: keeps the method below valid */
static jmethodID receive;

/* The JVM's view of this thread, which is attached if needed. */
static JNIEnv *environment(bool *attached) {
    JNIEnv *env = NULL;
    *attached = false;
    jint state = (*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6);
    if (state == JNI_OK) return env;
    if (state != JNI_EDETACHED) return NULL;
    JavaVMAttachArgs arguments = { JNI_VERSION_1_6, (char *)"snack", NULL };
    /* Android and desktop Java declare this parameter differently. */
#ifdef __ANDROID__
    jint result = (*vm)->AttachCurrentThreadAsDaemon(vm, &env, &arguments);
#else
    jint result = (*vm)->AttachCurrentThreadAsDaemon(vm, (void **)&env, &arguments);
#endif
    if (result != JNI_OK) return NULL;
    *attached = true;
    return env;
}

/* Events that always come from the engine's own thread. */
static bool is_state(int32_t kind) { return (kind >= SNACK_EVENT_SESSION && kind <= SNACK_EVENT_FIND) || kind == SNACK_EVENT_SCROLL; }

/* An array with these bytes, or NULL without an exception. */
static jbyteArray array(JNIEnv *env, const uint8_t *data, size_t length) {
    if (length > INT_MAX) return NULL;
    jbyteArray result = (*env)->NewByteArray(env, (jsize)length);
    if (!result) { (*env)->ExceptionClear(env); return NULL; }
    if (length > 0) (*env)->SetByteArrayRegion(env, result, 0, (jsize)length, (const jbyte *)data);
    return result;
}

/* Called by the engine on any thread, also a Java one that is inside
 * snack_send (a log line). */
static void on_event(void *context, int32_t kind, const uint8_t *data, size_t length) {
    const struct bridge *bridge = context;
    bool attached;
    JNIEnv *env = environment(&attached);
    if (!env) return;
    /* No Java code may run while an exception waits; put it back afterwards. */
    jthrowable waiting = (*env)->ExceptionOccurred(env);
    if (waiting) (*env)->ExceptionClear(env);
    /* NULL tells the receiver that there was no memory for the event. */
    jbyteArray bytes = array(env, data, length);
    (*env)->CallVoidMethod(env, bridge->receiver, receive, (jint)kind, bytes);
    /* The receiver catches everything. Should something get out, it must not
     * stay pending on the engine's thread. Its text can be private. */
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    /* Engine threads never return to Java, which would free these. */
    if (bytes) (*env)->DeleteLocalRef(env, bytes);
    if (waiting) { (*env)->Throw(env, waiting); (*env)->DeleteLocalRef(env, waiting); }
    /* A thread must leave the JVM before it ends. The engine's own stays until
     * its last event, as attaching for each one would be slow. Others, with a
     * request or a log line, come and go. */
    if (kind == SNACK_EVENT_STOPPED || (attached && !is_state(kind))) (*vm)->DetachCurrentThread(vm);
}

/* A copy of a Java array, to free. False without memory; NULL is no data. */
static bool copy(JNIEnv *env, jbyteArray array, uint8_t **data, size_t *length) {
    *data = NULL;
    *length = 0;
    if (!array) return true;
    jsize size = (*env)->GetArrayLength(env, array);
    if (size == 0) return true;
    *data = malloc((size_t)size);
    if (!*data) return false;
    (*env)->GetByteArrayRegion(env, array, 0, size, (jbyte *)*data);
    *length = (size_t)size;
    return true;
}

/* Passwords go through here, so nothing is left in freed memory. */
static void release(uint8_t *data, size_t length) {
    volatile uint8_t *byte = data;
    for (size_t i = 0; i < length; i++) byte[i] = 0;
    free(data);
}

static jint native_version(JNIEnv *env, jclass class) {
    (void)env; (void)class;
    /* 0 if the engine is not the one this file was compiled for. */
    return snack_abi_version() == SNACK_ABI_VERSION ? (jint)SNACK_ABI_VERSION : 0;
}

/* The handle. After an error 0, with the message in error[0] if there is one. */
static jlong native_start(JNIEnv *env, jclass class, jbyteArray config, jobject receiver, jobjectArray error) {
    (void)class;
    uint8_t *data;
    size_t length;
    if (!receiver || !copy(env, config, &data, &length)) return 0;
    struct bridge *bridge = calloc(1, sizeof *bridge);
    if (bridge) bridge->receiver = (*env)->NewGlobalRef(env, receiver);
    if (!bridge || !bridge->receiver) { free(bridge); release(data, length); return 0; }

    uint8_t *message = NULL;
    size_t message_length = 0;
    /* Events can arrive before this returns. They need only the receiver. */
    bridge->engine = snack_start(data, length, on_event, bridge, &message, &message_length);
    release(data, length);
    if (bridge->engine) return (jlong)(intptr_t)bridge;

    /* No callback comes after a failed start. */
    (*env)->DeleteGlobalRef(env, bridge->receiver);
    free(bridge);
    if (message) {
        jbyteArray text = array(env, message, message_length);
        if (text && error && (*env)->GetArrayLength(env, error) > 0) (*env)->SetObjectArrayElement(env, error, 0, text);
        snack_bytes_free(message, message_length);
    }
    return 0;
}

static struct bridge *bridge_of(jlong handle) { return (struct bridge *)(intptr_t)handle; }

static jint native_send(JNIEnv *env, jclass class, jlong handle, jbyteArray action) {
    (void)class;
    uint8_t *data;
    size_t length;
    if (!handle || !copy(env, action, &data, &length)) return SNACK_ERROR_ARGUMENT;
    jint result = snack_send(bridge_of(handle)->engine, data, length);
    release(data, length);
    return result;
}

static jint native_reply(JNIEnv *env, jclass class, jlong handle, jlong request, jint status, jbyteArray answer) {
    (void)class;
    uint8_t *data;
    size_t length;
    if (!handle || !copy(env, answer, &data, &length)) return SNACK_ERROR_ARGUMENT;
    jint result = snack_reply(bridge_of(handle)->engine, (uint64_t)request, status, data, length);
    release(data, length);
    return result;
}

static jint native_stop(JNIEnv *env, jclass class, jlong handle) {
    (void)env; (void)class;
    return handle ? snack_stop(bridge_of(handle)->engine) : SNACK_ERROR_ARGUMENT;
}

/* Waits. The handle is gone afterwards, unless the result is an error. */
static jint native_free(JNIEnv *env, jclass class, jlong handle) {
    (void)class;
    if (!handle) return SNACK_ERROR_ARGUMENT;
    struct bridge *bridge = bridge_of(handle);
    jint result = snack_free(bridge->engine);
    if (result != SNACK_OK) return result;
    (*env)->DeleteGlobalRef(env, bridge->receiver);
    free(bridge);
    return SNACK_OK;
}

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *machine, void *reserved) {
    (void)reserved;
    static const JNINativeMethod methods[] = {
        { (char *)"version", (char *)"()I", (void *)native_version },
        { (char *)"start", (char *)"([BL" RECEIVER ";[[B)J", (void *)native_start },
        { (char *)"send", (char *)"(J[B)I", (void *)native_send },
        { (char *)"reply", (char *)"(JJI[B)I", (void *)native_reply },
        { (char *)"stop", (char *)"(J)I", (void *)native_stop },
        { (char *)"free", (char *)"(J)I", (void *)native_free },
    };
    vm = machine;
    JNIEnv *env = NULL;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) return JNI_ERR;
    /* The app's classes can only be found here: engine threads see just the
     * system's class loader. */
    jclass receiver = (*env)->FindClass(env, RECEIVER);
    if (!receiver) return JNI_ERR;
    receiver_class = (*env)->NewGlobalRef(env, receiver);
    receive = (*env)->GetMethodID(env, receiver, "receive", "(I[B)V");
    jclass class = (*env)->FindClass(env, CLASS);
    if (!receiver_class || !receive || !class) return JNI_ERR;
    if ((*env)->RegisterNatives(env, class, methods, sizeof methods / sizeof *methods) != JNI_OK) return JNI_ERR;
    return JNI_VERSION_1_6;
}
