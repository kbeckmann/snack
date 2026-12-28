package org.snack.snack.engine;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * bridge.c with the real engine, in a new folder and without a login.
 * Needs only a JDK. Run by android/test.sh.
 */
public final class BridgeTest {
    private static final String ACCOUNT = "me@chat.invalid";
    private static final Pattern REQUEST = Pattern.compile("\"request\":(\\d+)");

    private static void check(boolean ok, String what) {
        if (!ok) throw new AssertionError(what);
    }

    private static byte[] bytes(String text) { return text.getBytes(StandardCharsets.UTF_8); }

    /** Answers requests and remembers events, as the app does. */
    private static final class App implements Native.Receiver {
        final List<String> events = new ArrayList<>();
        final CountDownLatch started = new CountDownLatch(1);
        final AtomicInteger calls = new AtomicInteger();
        final AtomicInteger freeInside = new AtomicInteger(1);
        final List<String> mistakes = new ArrayList<>();
        volatile long handle;
        volatile boolean freed;
        volatile boolean throwing;

        /** The bridge swallows exceptions, so mistakes in here are kept. */
        private void note(boolean ok, String what) {
            if (!ok) synchronized (mistakes) { mistakes.add(what); }
        }

        @Override public void receive(int kind, byte[] data) {
            note(!freed, "no event after free");
            calls.incrementAndGet();
            String text = new String(data, StandardCharsets.UTF_8);
            try { started.await(); } catch (InterruptedException e) { throw new AssertionError(e); }
            // The engine's thread cannot wait for itself.
            if (kind == 2 && freeInside.get() == 1) freeInside.set(Native.free(handle));
            if (kind >= 20) {
                Matcher request = REQUEST.matcher(text);
                note(request.find(), "a request has a number");
                long number = Long.parseLong(request.group(1));
                byte[] answer = switch (kind) {
                    case 20 -> bytes("päss 👋 \0 word");
                    case 23 -> bytes("[{\"host\":\".\",\"port\":0,\"priority\":0,\"weight\":0}]");
                    default -> null;
                };
                note(Native.reply(handle, number, 0, answer) == 0, "an answer is taken");
                note(Native.reply(handle, number, 0, answer) == -6, "but only once");
            }
            synchronized (events) { events.add(kind + " " + text); events.notifyAll(); }
            if (throwing) throw new IllegalStateException("must not end the engine");
        }

        void expect(int kind, String part) throws InterruptedException {
            long end = System.nanoTime() + 15_000_000_000L;
            synchronized (events) {
                while (events.stream().noneMatch(event -> event.startsWith(kind + " ") && event.contains(part))) {
                    long left = (end - System.nanoTime()) / 1_000_000;
                    check(left > 0, "no event " + kind + " with " + part);
                    events.wait(left);
                }
                events.clear();
            }
        }

        void act(String action) { check(Native.send(handle, bytes(action)) == 0, "sent: " + action); }

        static App start(Path folder) {
            App app = new App();
            byte[][] error = new byte[1][];
            String config = "{\"data_dir\":\"" + folder + "/data\",\"cache_dir\":\"" + folder + "/cache\",\"log\":\"debug\"}";
            app.handle = Native.start(bytes(config), app, error);
            check(app.handle != 0, error[0] == null ? "no message" : new String(error[0], StandardCharsets.UTF_8));
            app.started.countDown();
            return app;
        }

        void finish() throws InterruptedException {
            check(Native.free(handle) == 0, "freed");
            freed = true;
            int before = calls.get();
            Thread.sleep(20);
            check(calls.get() == before, "quiet after free");
            check(mistakes.isEmpty(), mistakes.toString());
        }
    }

    private static void refuse(byte[] config, Native.Receiver receiver, boolean message) {
        byte[][] error = new byte[1][];
        check(Native.start(config, receiver, error) == 0, "refused");
        check((error[0] != null) == message, "with a message");
        check(Native.start(config, receiver, null) == 0, "refused without a place for the message");
    }

    public static void main(String[] arguments) throws Exception {
        System.load(arguments[0]);
        Path folder = Path.of(arguments[1]);
        check(Native.version() == Native.VERSION, "versions");
        Native.Receiver nobody = (kind, data) -> {};
        refuse(null, nobody, true);
        refuse(bytes("{"), nobody, true);
        refuse(bytes("{\"data_dir\":\"relative\",\"cache_dir\":\"/tmp\"}"), nobody, true);
        refuse(bytes("{}"), null, false);
        check(Native.send(0, null) == -1 && Native.reply(0, 1, 0, null) == -1 && Native.stop(0) == -1 && Native.free(0) == -1, "no engine");

        App app = App.start(folder);
        app.expect(1, "\"phase\":\"login\"");
        app.act("{\"a\":\"resync\"}");
        app.expect(2, "groups");
        check(app.freeInside.get() == -5, "free is refused in the callback");
        refuse(bytes("{\"data_dir\":\"/tmp\",\"cache_dir\":\"/tmp\"}"), nobody, true);
        check(Native.send(app.handle, null) == -2 && Native.send(app.handle, new byte[] {(byte) 0xff}) == -2, "encoding");
        check(Native.send(app.handle, bytes("{\"a\":\"no such action\"}")) == -3, "unknown action");
        app.act("{\"a\":\"login\",\"jid\":\"" + ACCOUNT + "\",\"password\":\"x 👋\",\"remember\":false}");
        app.expect(1, "explicitly unavailable");

        // Exceptions from the receiver, and actions from many threads.
        app.throwing = true;
        Thread[] threads = new Thread[6];
        AtomicInteger wrong = new AtomicInteger();
        for (int i = 0; i < threads.length; i++) {
            threads[i] = new Thread(() -> {
                for (int n = 0; n < 3000; n++) {
                    if (Native.send(app.handle, bytes("{\"a\":\"covered\",\"covered\":" + (n % 2 == 0) + "}")) != 0) wrong.incrementAndGet();
                    if (Native.reply(app.handle, 1L << 40, 0, new byte[3]) != -6) wrong.incrementAndGet();
                    if (n % 500 == 0) app.act("{\"a\":\"resync\"}");
                }
            });
            threads[i].start();
        }
        for (Thread thread : threads) thread.join();
        check(wrong.get() == 0, "actions from many threads");
        app.throwing = false;
        app.act("{\"a\":\"resync\"}");
        app.expect(1, "\"phase\":\"login\"");
        check(Native.stop(app.handle) == 0, "stopped");
        app.expect(13, "\"error\":null");
        check(Native.send(app.handle, bytes("{\"a\":\"resync\"}")) == -4, "nothing runs any more");
        app.finish();

        // A saved login asks for its secret.
        Files.writeString(folder.resolve("data/config.toml"), "jid = \"" + ACCOUNT + "\"\n");
        App saved = App.start(folder);
        saved.expect(20, ACCOUNT);
        saved.finish();

        // More events than a thread has local references, then starts and stops
        // that would show a leaked thread.
        for (int i = 0; i < 40; i++) {
            App again = App.start(folder);
            if (i == 0) for (int n = 0; n < 5000; n++) again.act("{\"a\":\"resync\"}");
            again.finish();
        }
        for (int i = 0; i < 100 && engineThreads() > 0; i++) Thread.sleep(20);
        check(engineThreads() == 0, engineThreads() + " threads are left");
        System.out.println("JNI layer: ok");
    }

    private static long engineThreads() {
        return Thread.getAllStackTraces().keySet().stream().filter(thread -> thread.getName().startsWith("snack")).count();
    }
}
