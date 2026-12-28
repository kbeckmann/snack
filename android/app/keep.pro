# bridge.c looks these up by name.
-keep class org.snack.snack.engine.Native { native <methods>; }
-keep interface org.snack.snack.engine.Native$Receiver { *; }
# Names in error reports; the source is open anyway.
-dontobfuscate
