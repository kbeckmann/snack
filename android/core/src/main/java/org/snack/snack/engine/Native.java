package org.snack.snack.engine;

/**
 * The engine's C interface through bridge.c. Java rather than Kotlin, so that
 * it can be tested with nothing but a JDK. Everything else uses Engine.
 */
final class Native {
    /** Hears every event, on any thread and also before start returns. Must not throw. */
    interface Receiver {
        /** {@code data} is JSON in UTF-8, or null if there was no memory for it. */
        void receive(int kind, byte[] data);
    }

    static final int VERSION = 1;

    private Native() {}

    /** VERSION, or something else if the parts do not fit together. */
    static native int version();

    /** A handle, or 0 with a message in {@code error[0]}, if there is one. */
    static native long start(byte[] config, Receiver receiver, byte[][] error);

    static native int send(long handle, byte[] action);

    static native int reply(long handle, long request, int status, byte[] data);

    static native int stop(long handle);

    /** Waits for the engine. Nothing may use the handle during or after it. */
    static native int free(long handle);
}
