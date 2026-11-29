# Kilox project status

This page describes the local runtime branch and preserves dated reference
baselines. The [public project status](https://github.com/H3nb/Kilox/blob/main/docs/project-status.md)
records what GitHub contributors can reproduce from `main`.

## Local CLDC 1.1 and MIDP 2.1 integration

The local `codex/cldc-midp-runtime` branch contains the integrated bounded
runtime. On Windows MSVC, `48f6fc3` passed formatting, strict all-target
Clippy and all 716 tests in the locked offline Cargo suite. In the corpus
replay at `6b17efd`, all 69 package/profile outcomes matched the prior
candidate. Three Canvas packages reproduced 360 ticks of frame checksums
and final checkpoint bytes after fresh-process restore. The interactive Form
passed lifecycle, input, command and restore checks.

Both CLDC substring-search overloads link. Guest `Reader` subclasses can
use the protected constructors and inherit virtual character reads. An
original fixture resumes inside both inherited `read` and `Reader.skip` in
a fresh process. The latter holds the captured reader lock across virtual
reads and releases it on return or exception. The one-argument
`InputStreamReader` decodes ISO-8859-1 through virtual guest stream calls.
An original fixture resumes a pending read in a fresh process while retaining
the reader's monitor. A guest `Writer` subclass can use either protected
constructor and inherit UTF-16 convenience writes through virtual dispatch.
Its original fixture resumes the ranged write while the subclass holds its
configured lock. Named encodings and `OutputStreamWriter` remain open.

The guest `Random` binding supplies the seeded generator, protected dispatch
and monitor behavior. A fresh process continues the same sequence from the
checkpoint. The guest [Vector binding](cldc-library-coverage.md#guest-vector)
supports construction, protected storage, positional operations, and search
and removal through virtual guest equality. The fixtures restore a pending
insertion and a nested equality call while holding the receiver monitor.
`Stack` inherits that storage and supports its constructor and all five
declared operations, including `EmptyStackException` on empty peek and pop.
A separate process resumes an active Stack search while its Vector call holds
the same monitor. The Vector enumeration at `fccf0c3` keeps independent live
cursors on guest fields. Its source Vector survives collection and a pending
cursor read resumes in a different process. Vector text conversion remains
open.

Virtual `Object.equals` and `hashCode` dispatch to guest overrides and the
bound String, Integer and Long implementations. The defaults use stable VM
identities. `WeakReference` clears weak-only referents under collection while
preserving ordinary strong fields in subclasses. Original fixtures recover
both live and cleared references in a fresh process.

The four [CLDC Float and Double bit conversions](cldc-library-coverage.md#scalar-float-and-double-bit-conversion)
preserve signed zero and infinity and canonicalize NaNs when converting a
floating value to bits.

`String.replace`, `String.regionMatches` and eight `String.valueOf` overloads
run in both the singleton and closed-bundle preparers. The
[StringBuffer array bindings](cldc-library-coverage.md#mutable-stringbuffer)
append, insert and copy UTF-16 units with validated ranges. An original fixture
retains the resulting buffer and array through fresh-process restore.

`Float.toString` and `String.valueOf(float)` use binary32 formatting.
`System.getProperty` supplies deterministic emulated platform, configuration,
profile, and default encoding values. `System.identityHashCode` preserves
its result through GC and fresh-process restore.

[MIDlet.getAppProperty](architecture.md#2-boundary-of-responsibility) uses
exact JAD lookup before manifest fallback. The checkpoint identity includes the
JAD property fingerprint when the getter is used. An original fixture resumes
with the same JAD and rejects a changed descriptor before mutating the target.

Package-backed `Class.getResourceAsStream` keeps independent cursors and marks
over shared verified bytes. An original MIDP 2.1 fixture reads a 1,738,360-byte
DEFLATE entry and resumes both streams in a fresh process. Checkpoint restore
rejects missing entries, length mismatches and out-of-bounds cursor and mark
values before mutating the target session.

The optional expanded MIDlet heap allows 256 object records. A single byte
array can use the existing 4 MiB aggregate array payload budget. The default
profile still limits the heap to 64 records and each array to 1,048,576
elements. Original fixtures verify collection and monitor use above 64
records, a 1,738,360-byte guest array after fresh-process restore, atomic
allocation failure at the bounds, and rejection of cross-profile restore.
The opt-in `Large` profile admits 4,096 object records and shares 262,144
field slots across user instances. Direct and reflective allocation can
trigger collection at the field cap. Restore validates the budget before
allocating decoded fields and rejects images from other heap profiles.
Canvas viewport state and resource streams compose under all three profiles.
Construction cleanup skips previously scanned, initialized records. Its
scan position is derived from monotonic object IDs and rebuilt on restore.

- The [package launcher](architecture.md#2-boundary-of-responsibility)
  selects a numbered MIDlet from local JAR/JAD metadata. The composition
  fixture uses the MIDP 2.1 `MIDP.CLDC` declaration and restores Canvas input
  and graphics state in a fresh process.
- MIDlet launch [admits 2,048 classes and 4 MiB of class bytes](wp02-execution-contract.md#explicit-roots-from-package-bytes).
  An original 1,101-class MIDP 2.1 package restores a typed array holding its
  MIDlet instance in a fresh process. Pause and restart produce the same
  checkpoint bytes as uninterrupted execution.
- The [closed bundle](wp02-execution-contract.md#w21-bounded-closed-class-bundle)
  accepts legacy class-file versions through 48.0 under the existing limits.
  Optional legacy `StackMap` frames are checked against inferred method types.
  Package-private declarations follow the shared runtime-package access
  model. Guest calls admit package-private methods and constructors, including
  virtual and superclass dispatch. Package-private virtual calls skip
  unrelated declarations in foreign subclasses. [Class initialization](wp02-execution-contract.md#local-class-initialization)
  runs at first active use, including MIDlet launch. A packaged MIDlet
  restores a sleeping initializer with a second thread waiting for it in a
  fresh process, then checks both successful and erroneous classes on pause.
  A session that cancels the host request of an initializing context releases
  its peer with `NoClassDefFoundError` and preserves the failed status on restore. Exact `Object[]` preserves referenced identities across GC,
  overlapping array copy and fresh-process recovery.
  Exact `boolean[]` supports CLDC allocation, low-bit stores, same-kind
  array copy, and validated recovery.
  Exact `short[]` supports signed loads, narrowed stores, and same-kind
  array copy. A packaged MIDlet resumes a suspended copy helper in a fresh
  process and reaches the same checkpoint after pausing.
  [Multidimensional arrays](wp02-execution-contract.md#local-reference-array-execution)
  support ragged rows, covariance and bounded tree allocation. A packaged
  MIDlet restores aliased and partially allocated rows in a fresh process.
  The [operand stack](wp02-execution-contract.md#operand-stack-permutations)
  admits all category forms of the duplication and exchange instructions.
  A fresh process resumes a long array store after `dup2_x2`.
  All eight primitive element kinds support loads, stores and array copy.
  A packaged MIDlet restores `long[]`, `float[][]`, and `double[]` with
  signed zeros, NaN, subnormals and wide arguments in a suspended call.
  Scalar `double` uses two JVM slots for arguments, locals and operand
  stacks. A packaged MIDlet restores double-valued fields and a suspended
  nested call in a fresh process and reaches the same final state.
  Protected method calls enforce runtime-package and subclass receiver
  access. A fresh process resumes a suspended protected superclass call.
  Resolved virtual and interface calls accept a closed bundle without a
  concrete receiver class. A fresh process restores the null-receiver
  exceptions at both invocation sites.
- [Canvas pointer input](graphics-lcdui-contract.md#canvas-pointer-input)
  delivers host press, drag and release alongside keys. A packaged MIDlet
  resumes a suspended pointer callback in a fresh process before handling
  the remaining queued input.
  Scalar `byte`, `short`, and `char` fields support ordinary loads and
  width-normalized stores. Restore rejects field values outside the
  declared range.
- [CLDC thread priorities](wp05-concurrency-contract.md#local-guest-thread-slice)
  affect ready-queue selection, preserve FIFO order for equal values and
  carry into newly created Thread objects. A packaged MIDlet restores
  three sleeping workers in a fresh process and reproduces their dispatch
  and the final checkpoint.
- [Canvas key translation](graphics-lcdui-contract.md#gamecanvas-buffers-and-keys)
  maps the nine MIDP game actions and keypad aliases with the same table
  as GameCanvas polling. An original MIDlet restores caught argument errors,
  held aliases and the same final polling results.
- [Canvas screen modes](graphics-lcdui-contract.md#canvas-screen-modes) change
  the drawable height when a normal-mode command row is present. A packaged
  GameCanvas restores a suspended size notification in a fresh process and
  checks paint clipping, buffer flushes and command delivery in both modes.
- [Double conversion](cldc-library-coverage.md#scalar-double-conversion)
  binds the two static CLDC decimal methods. A fresh process restores a
  formatted guest String and a caught parse exception with its guest trace.
  Closed bundles also admit `new NumberFormatException()`. The constructor
  fixture throws, catches and restores the same exception with its trace
  in a program without floating-point operations.
- [CLDC Math](cldc-library-coverage.md#scalar-math) binds the numeric methods
  and both constants. A fresh process restores signed zero, the integer
  minima and Math's runtime type before continuing the guest calculations.
- [StringBuffer](cldc-library-coverage.md#mutable-stringbuffer) supports
  empty construction, append of String, char, boolean, int and long values,
  and conversion to immutable Strings. A fresh process resumes an append
  of the minimum long blocked at the buffer's monitor.
- `String.equalsIgnoreCase(String)` compares UTF-16 code units using the
  default CLDC Latin-1 case pairs. A fresh process restores the compared
  Strings and the exception thrown by a call on a null receiver.
- [CLDC String byte conversion](cldc-library-coverage.md#local-utf-16-string-binding-and-backend)
  supports construction from a whole byte array or span and returns fresh
  byte arrays from `getBytes()`, using the Kilox ISO-8859-1 default.
  Character searches apply CLDC's signed index rules to UTF-16 units.
  A fresh process restores a returned byte array held through an Object field.
- `System.currentTimeMillis()` reads the session's signed Unix wall clock.
  A fresh process restores its fractional millisecond and resumes a guest
  `Thread.sleep` with independent timer pacing.
- `System.gc()` collects discarded objects below allocation pressure.
  A fresh process performs the requested collection and resumes a sleeping
  thread with its local array intact.
- [CLDC Integer and Long](cldc-library-coverage.md#guest-integer-and-long)
  support boxing, numeric conversion, equality, hashing, formatting and
  parsing. Integer adds unsigned formatting and allocating `valueOf`.
  A fresh process restores boxed values and a caught parse fault.
  PCM listener events use Long for playback positions in microseconds.
- [Checked I/O exceptions](cldc-library-coverage.md#checked-io-exceptions)
  support zero-argument and String construction, guest subclasses, and
  checked catch matching. A fresh process resumes `Throwable.getMessage()`
  with the original exception, trace, and message identity.
  The same constructor and message paths support CLDC
  [reflection exceptions](cldc-library-coverage.md#class-reflection-and-suite-resources).
  A fresh process restores caught `InstantiationException` and
  `IllegalAccessException` objects with their traces and detail messages.
- [CLDC reflective construction](cldc-library-coverage.md#class-reflection-and-suite-resources)
  uses the caller's access rights and runs the ordinary class initializer
  and zero-argument constructor. A fresh process resumes the reflective call
  during class initialization and constructs two distinct objects.
- [Guest byte input](cldc-library-coverage.md#guest-byte-input) supports
  virtual `InputStream` reads, partial transfers after an I/O fault and
  byte-array streams with a shared backing array. A fresh process recovers
  the marked stream and its array alias.
- [Data input](cldc-library-coverage.md#data-input) supports primitive binary
  reads, `readFully`, `skipBytes` and modified UTF-8 through `DataInput`.
  A fresh process resumes a suspended `readInt()`. Ten local packages
  reference `DataInputStream` while their launch results retain the
  distribution below.
- [Data output](cldc-library-coverage.md#data-output) writes primitive values
  and modified UTF-8 through `DataOutput`. A fresh process resumes
  `writeInt()` without repeating its first byte. The round-trip checks flush
  before close and preserves the closed state across restore. Ten local
  packages reference `DataOutputStream`.
- [Class reflection and suite resources](cldc-library-coverage.md#class-reflection-and-suite-resources)
  support closed-bundle type lookup and guest reads from the suite JAR. A
  packaged MIDP 2.1 fixture resumes two independent resource cursors in a
  fresh process and reaches the same final checkpoint. Thirteen local
  packages reference this resource API.
- [MIDP timers](wp05-concurrency-contract.md#guest-midp-timers)
  support relative one-shot, fixed-delay and fixed-rate callbacks, plus
  cancellation. An original suite restores a sleeping task and its queued
  peers in another process and reaches the same final checkpoint.
- [MIDP PCM playback](architecture.md#package-pcm-playback) reads WAV from
  guest input streams or suite resources. An original MIDlet resumes a
  suspended read and an active loop in fresh processes. The headless host
  can render PCM with the restored offset, gain and loop count. A separate
  MIDlet resumes a sleeping PlayerListener, then receives queued loop,
  stop, volume and close notifications in order.
- [LCDUI Image from InputStream](graphics-lcdui-contract.md#inputstream-factory)
  decodes PNG through guest virtual reads, including suspended and short
  reads. A fresh process restores while a chunk header is split between
  buffers and returns the same pixels and checkpoint.
- [LCDUI image regions](graphics-lcdui-contract.md#cropped-and-transformed-image-factory)
  support immutable cropped and transformed copies with preserved alpha.
  A fresh process resumes a pending factory call after collection.
- [LCDUI arcs](graphics-lcdui-contract.md#lcdui-arcs) fill and outline signed
  elliptical sectors. An original fixture restores the image, clip,
  translation and color before a second fill and a solid outline.
- [LCDUI rounded rectangles](graphics-lcdui-contract.md#lcdui-rounded-rectangle-fill)
  fill image and screen targets with translated, clipped pixel-center ellipse
  corners; the original guest fixture checks exact pixels and diameter policy.
- [JVM wide locals](wp02-execution-contract.md#widened-local-instructions)
  support typed loads, stores and signed 16-bit increments. Standalone and
  scheduler checkpoints restore a live value in local 300 in a fresh process.
- [CLDC PrintStream](cldc-library-coverage.md#printstream-and-standard-output)
  exposes recoverable standard output and error bytes and wraps guest
  OutputStreams. A fresh process resumes a suspended write and preserves
  the stream's error and close behavior.
- [CLDC StringBuffer](cldc-library-coverage.md#mutable-stringbuffer) binds all
  three constructors, capacity operations, and String insertion. A fresh process
  restores copied UTF-16 contents, a zero-capacity buffer, caught constructor
  and insertion faults, and a pending insertion holding the buffer monitor.
  [String(StringBuffer)](cldc-library-coverage.md#local-utf-16-string-binding-and-backend)
  copies the contents into a distinct immutable String that survives restore
  independently of the source buffer.
- [LCDUI Font and text](graphics-lcdui-contract.md#guest-font-and-graphics-text)
  use the bundled bitmap for metrics and Canvas or image drawing. An
  original MIDlet retains an image font across collection and resumes a
  Canvas paint with matching pixels and checkpoint bytes in a fresh process.
- The [Canvas and Form command path](graphics-lcdui-contract.md#canvas-and-form-commands)
  exposes registered command metadata and dispatches host selection through
  the serialized LCDUI callback lane. A fresh process restores registered
  Form commands after collection and resumes callbacks whose command and
  listener have already been removed by the guest.
- [Form](graphics-lcdui-contract.md#form-and-display-only-items) supports
  display-only StringItems, list mutations, line scrolling and guest subclass
  fields. A fresh process resumes both a visible scrolled Form and an
  in-flight `append` without replaying the insertion.
- [TextField](graphics-lcdui-contract.md#textfield-and-item-changes) supports
  guest String and constraint operations and committed host edits in a
  foreground Form. The ItemStateListener sees changed user text through the
  serialized LCDUI lane. A fresh process resumes queued and running
  callbacks and reaches the same state without repeating guest writes.
- [ChoiceGroup](graphics-lcdui-contract.md#choicegroup-selections) supports
  exclusive, multiple, and popup selection, including calls through Choice
  and the array constructor. A MIDlet launched from its package manifest
  restores selection, a boolean array, mutable-image capture, and the
  original item callback in a fresh process.
- [LCDUI List](graphics-lcdui-contract.md#lcdui-list) supports implicit,
  exclusive and multiple selections. A packaged MIDlet restores a queued
  select command and repeats keyboard and host selection to the same final
  checkpoint. The closed-bundle verifier also admits protected guest field
  declarations and enforces the declaring-package and subclass checks.
- [Alert](graphics-lcdui-contract.md#alert-presentation-and-dismissal)
  supports content snapshots, ordinary and explicit return screens, virtual
  timeout, and application commands. A packaged MIDlet restores both a
  running countdown and a partially executed command listener in a fresh
  process.
- [GameCanvas](graphics-lcdui-contract.md#gamecanvas-buffers-and-keys) has
  per-instance buffers, independent Graphics state and full or clipped
  flushes. A fresh-process MIDlet test restores a released key's latch
  together with the buffer and observes the original action once.
- The [guest Thread slice](wp05-concurrency-contract.md#local-guest-thread-slice)
  runs subclasses and `Thread(Runnable)` targets on the shared scheduler.
  A sleeping guest thread resumes in a fresh process at its virtual
  deadline. The test also checks liveness, completion and duplicate-start
  rejection.
- In-memory CLDC output streams preserve guest buffer identity and resume
  stepped write loops. The [guest RecordStore binding](architecture.md#session-records-and-host-persistence)
  supports same-package store and record operations. An attached host
  `RecordSlot` commits each mutation before returning. Fresh-process tests
  check committed bytes, recovery of an open handle, failed-commit isolation
  and rejection of a checkpoint older than the committed records.

All 11 local CLDC 1.1/MIDP 2.1 application pairs still stop in bundle
preparation. Eight fail on unresolved interface references. Seven first need
SIP Connections (two pairs), RMI, Content Handler, Location, Payment, or AMMS.
Three pairs have field descriptors outside the supported subset.
Package-private access and scalar support move the GameCanvas sample past its
`Display`, `Z` and `F` fields. Its first unsupported descriptor now
refers to `javax.microedition.khronos.egl.EGL10` from optional
[JSR 239](https://www.jcp.org/en/jsr/proposalDetails?id=239).
Original boolean, scalar float and typed reference-array proofs completed
after checkpoint restore in separate processes. A local MIDlet using both
float and typed arrays restored its active state and completed a pause.
A second sample advanced past `String[]` to `javax.microedition.global.Formatter`
from optional [JSR 238](https://www.jcp.org/en/jsr/detail?id=238). The third
descriptor failure first encounters `javax.microedition.apdu.APDUConnection`
from optional [JSR 177](https://www.jcp.org/en/jsr/proposalDetails?id=177).

Of the 12 additional CLDC 1.1/MIDP 2.0 pairs, one now completes startup and
reaches `Active`. A local probe committed edits to two visible TextFields,
activated a Form command and captured a checkpoint before executing the
listener. A fresh process resumed the command and produced the same final
checkpoint bytes. The uninterrupted run also completed `pauseApp`, a second
`startApp` and `destroyApp`, reaching `Paused`, `Active` and `Destroyed`
in order. This sample previously stopped at `StringBuffer` allocation.

Across both MIDP versions, 19 pairs still stop in preparation. Twelve hit
class-reference resolution and seven reach field-descriptor admission. Three
other MIDP 2.0 pairs now pass `short[][]`, `long[]`, LCDUI
`Font`, class-initializer declarations, package-private methods, and CLDC
`Thread.setPriority(int)`. They now resolve MIDP `Canvas.getGameAction(int)`
through a guest subclass and pass JVM stack permutations and CLDC
`String.equalsIgnoreCase(String)`. Preparation accepts the checked catch
types `InstantiationException` and `IllegalAccessException` and resolves
`Class.newInstance()`. They also resolve `Canvas.setFullScreenMode(boolean)`
through a guest subclass and CLDC `Math.max(int, int)`. Preparation accepts
a resolved virtual call with no concrete receiver class in the bundle.
All three pass `Canvas.hasPointerMotionEvents()` through a guest subclass,
then resolve CLDC `String(byte[])`, `String.lastIndexOf(int)` and
`StringBuffer.append(char)`. Preparation also resolves
`System.currentTimeMillis()`, `System.gc()`, MMAPI
`Player.removePlayerListener(PlayerListener)` and CLDC
`Integer.toString(int)`. The three pairs resolve LCDUI
`Image.createImage(InputStream)` and `Graphics.fillArc`. They now pass
JVM `wide iinc`, CLDC `System.out` of type `PrintStream`,
`StringBuffer(String)`, `StringBuffer.insert(int, String)`, and
`String(StringBuffer)`. They also resolve LCDUI `Graphics.drawArc` and
CLDC `String.toLowerCase()`. They also resolve the LCDUI cropped image
factory and `String.indexOf(String)`. All three pass the legacy
`StackMap` check at instruction offset 2486 after exception edges retain
instruction-entry locals. They also pass the protected guest constructor
call at offset 119 and reach Active. The original constructor fixture
verifies that a guest reference published before an exception remains usable
after a catch and a fresh-process restore.
The archives have identical class bytes, with 14 initializer declarations
across 236 classes. Six local pairs have advanced beyond resolution of
`Player` or `PlayerListener` type identities.
The default heap reproduces the prior corpus outcomes. Two variants stop at
64 object records, and the third stops on its 1,738,360-byte allocation at
offset 19 after opening the DEFLATE resource. With the expanded profile, all
three return from `startApp` and reach a Canvas. Execution then stops at the
256-record heap limit at offset 138. Both profiles were run on the same 23
package pairs with a 240 by 320 surface. The interactive Form passes input,
command dispatch, fresh-process recovery and pause/resume/destroy with both
profiles. Another MIDP 2.0 pair still
encounters `VideoControl`.

Each of the three Canvas variants can checkpoint with a settled lifecycle
and 32 object records, before it draws a visible frame. A fresh process
restores each Canvas and writes back an identical checkpoint.

Pacing the accepted profile with a wall-clock sample, 60 Hz virtual-time
updates, and queued keypad input reproduces the 256-record stop before any
pixel changes. All three variants exhaust an isolated 1,024-record profile
within a million steps. Application instances account for 572–652 records,
with 189–316 ordinary Strings and 12 interned Strings.

With an isolated 4,096-record diagnostic build, all three first change the
surface between ticks 29 and 42. At four seconds of simulated host time the
MIDlets remain Active with a Canvas selected and a Quiescent scheduler. The
heaps contain 1,174–1,438 records. The diagnostic changes only the record cap.
A separate run with the cleanup optimization captures one drawn Canvas at
tick 42 with 1,306 records. A fresh process restores the visible frame and
produces an identical checkpoint.

The integrated `Large` profile at `4baef63` reproduces the first visible
frames at ticks 42, 29, and 33. After restore in a fresh process, each MIDlet
stays Active with a Canvas for another 360 ticks (six simulated seconds)
under the same timed keypad input. Its frame-sequence checksum and final
checkpoint match the uninterrupted run. The ending heaps hold 1,275–1,548
records. The interactive Form passes input, command dispatch, fresh-process
recovery and pause/resume/destroy with `Large`. Across 69 runs on the same
23 pairs, all 46 legacy and expanded outcomes and diagnostics match the
earlier run.

The subsequent text, stream, system and MIDlet-property bindings at `4b14d46`
preserve all 69 outcomes and diagnostics. The three Canvas replay checks
and the interactive Form lifecycle and input checks also pass.

An additional 94 distinct JARs declare CLDC 1.1 and MIDP 2.1 in their main
manifest and were tested directly without a JAD. The central directories
contain 93 distinct class inventories. All stop in preparation. For the 80
archives first stopped by a field descriptor, the missing types are
`Vector` (34), `Sprite` or its array form (29), `Hashtable` (15),
`Stack` (1) and `TextBox` (1). Two other archives first need String
`ConstantValue`. After closed-bundle preparation at `83b96aa` began skipping
opaque Code metadata, one archive advanced to an unresolved method at bytecode
offset 179. The other 93 preparation outcomes matched the earlier run.

After the `Vector` binding at `4b4d9db`, all 94 still stopped in preparation.
A diagnostic that recorded the first rejected field type showed that all
34 of the former `Vector` blockers reached the next field check, 29 at
`Sprite` or `Sprite[]` and five at `Hashtable`. Across the 94 archives,
the first rejected field type is now `Sprite` or `Sprite[]` in 58,
`Hashtable` in 20, `Stack` in one, and `TextBox` in one. The release builds at
`0bac52a` and `6b17efd` produced the same 94 preparation diagnostics.
At `48f6fc3`, the Stack case moved from field resolution to method admission.
The rejected method has flags `0x0022` (`private synchronized`). All 94 still
stop during preparation, with 93 matching the prior diagnostics. In the
parsed classes, 13 archives declare synchronized instance methods and one
declares a synchronized static method. One archive contains an unparsed
class. These declarations alone establish no runtime reachability.

Closed bundles at `96506dd` assign String `ConstantValue` through the interned
literal pool immediately before the declaring initializer. The original
fixtures regenerate byte for byte and recover the constant after a process
restart. Both archives previously blocked by this attribute advance to
method resolution. Their next unresolved references are
`Display.callSerially(Runnable)` and `IOException.toString()`. The other 92
archive outcomes match the Stack candidate.

The local Layer and Sprite binding at `6549304` covers position, visibility,
frame sequences, transforms, reference pixels and painting. The original
Sprite fixture checks rendered pixels and restores a Sprite and Sprite array
in a separate process. Collision, image replacement and copy construction
remain open. Formatting, strict all-target Clippy and 725 locked offline
Cargo tests passed on Windows MSVC at that revision.

All 58 additional MIDP 2.1 JARs with a first Sprite or Sprite array field
rejection passed that check at `6549304`. The next first field is
`Hashtable` in 46, `TiledLayer` in three and `LayerManager` in one.
Eight proceed beyond the field descriptor check. Across the full 94-JAR
set, `Hashtable` is the first field blocker in 67, and all 94 still stop
during preparation. A separate release run matched all 69 earlier paired
package/profile diagnostics, repeated three 360-tick Canvas continuations
through fresh-process restore, and verified Form input, commands, and
pause/resume/destroy.

Local runtime commit `2bf3bbe` binds CLDC Hashtable construction, key lookup
and mutation, size, clearing, and protected rehash. An original fixture
checks colliding keys, reentrant mutation, and fresh-process recovery while
a guest equality call is active. Formatting, strict all-target Clippy, and
727 locked offline Cargo tests passed on Windows MSVC.

The same 67 archives now pass the Hashtable field check. Of those, 65
advance beyond field descriptor resolution. The other two next need
`java.lang.Runtime` and `HttpConnection`. All 94 archives in the additional
corpus still stop during preparation.

Local commit `c197647` supports synchronized guest instance methods. The
fixture checks private and virtual entry, contention, reentrant acquisition,
exception release, and fresh-process recovery. Formatting, strict all-target
Clippy, and 729 locked offline Cargo tests passed on Windows MSVC. Static
synchronized methods remain open.

The additional corpus at `3a55f9d` still stops during preparation. Seven JARs
that previously stopped on method access flags now report different first
failures. At the Hashtable baseline, method-resolution diagnostics identified
`Thread.currentThread()` as the first unresolved symbol in 52 of 94 JARs.
Those 52 preparation outcomes are unchanged by the monitor increment.

Local runtime commit `2d39070` includes MIDP HTTP GET through a host-supplied
adapter and CLDC `Throwable.toString()` through the runtime class name and
virtual `getMessage()`. Original fixtures recover a partially read HTTP body
and a suspended message override in new processes. The HTTP tests use a
deterministic in-memory adapter. Formatting, strict all-target Clippy, and
744 locked offline Cargo tests passed on Windows MSVC.

The archive that stopped on `IOException.toString()` now reaches an unresolved
`Image.createImage(...)` call. The archive that stopped on an `HttpConnection`
field next needs `TiledLayer`. All 94 additional archives still stop during
preparation. A constant-pool scan found `Image.createImage(String)` references
in 88 archives.

A release run at `44b18d1` matched all 69 paired package/profile diagnostics.
Three Canvas applications each replayed 360 ticks across fresh-process
recovery. An interactive Form passed fresh-process restore, text input,
command delivery, and a pause/resume/destroy cycle from the checkpoint.

At `b97dde3`, `Object.toString()` combines the runtime class name with
the unsigned hexadecimal result of virtual `hashCode()`. An original fixture
checks array names, platform and guest overrides, explicit superclass calls,
and fresh-process recovery while a hash override runs. The 94 additional
JAR preparation outcomes stayed the same.

At local runtime commit `28fd6a7`, scheduler-backed `Thread.currentThread()`
returns the same guest `Thread` object in a started worker and provides a
stable identity for root and callback contexts. Original fixtures verify
identity, priority, garbage collection, and fresh-process checkpoint recovery.
Formatting, strict all-target Clippy and 749 locked offline tests passed on
Windows MSVC.

All 52 archives that first stopped at `Thread.currentThread()` now pass that
call's preparation. The next blockers for those archives are
`Canvas.serviceRepaints()` in 15, a method resource limit in 14,
`Image.createImage(String)` in 12, `RecordStore.enumerateRecords(...)` in five,
`Graphics.setStrokeStyle(int)` in three, `StringBuffer.append(Object)` in two,
and `Sprite.collidesWith(Sprite, boolean)` in one. All 94 additional archives
still stop during preparation. Production and diagnostic probes agreed on
all 94 results.

Local runtime `acf7dcf` includes `Graphics.fillRoundRect()` for
mutable images and Canvas, and `Image.createImage(String)` for bounded
immutable PNG resources in the suite. MIDlet preparation accepts up to
16,384 code bytes per method within a frame-weighted verification budget.
An original MIDlet resumes inside a long `startApp()` method in a new
process. Formatting, strict all-target Clippy and 756 locked offline tests
passed on Windows MSVC.

One of the 94 additional archives that previously stopped on `fillRoundRect()`
entered `Active` and drew its Canvas on the first tick. It ran for 240
ticks in the initial probe. A second probe replayed 360 ticks with a queued
key press and release, then paused, resumed and destroyed the MIDlet.
Fresh-process restore produced the same frame digest and final checkpoint.

The 14 archives previously stopped by the method bytecode limit advanced to
method resolution. The 14 that first stopped on named image loading advanced
past that call. The remaining 93 archives stopped during preparation.
Production and diagnostic outcomes agreed across all 94. The most common
first unresolved calls were `RecordStore.enumerateRecords(...)` (24) and
`Canvas.serviceRepaints()` (16).

At local runtime `a5491d7`, `StringBuffer.setLength(int)` truncates or
pads with NUL, `insert(int, char)` inserts one UTF-16 unit, and
`append(Object)` dispatches the argument's virtual `toString()`. A
fixture restores during conversion in a fresh process and checks reentrant
mutation and monitor release after a guest exception. RMS now reads record
sizes and copies data into a caller-provided buffer after validating the
destination range. The original RMS fixture checks persisted sizes, empty
records, offset reads and preservation of the buffer on a rejected copy.
Formatting, strict all-target Clippy and 757 locked offline tests passed on
Windows MSVC.

Four of the 94 additional archives advanced beyond their first StringBuffer
blocker. One subsequently advanced past both new RMS reads and reached
`MIDlet.platformRequest(String)`. The previously launched Canvas still
replayed 360 ticks and completed pause, resume and destroy after
fresh-process restore. The remaining 93 archives stopped during
preparation. The most common first unresolved calls were
`RecordStore.enumerateRecords(...)` (26), `Canvas.serviceRepaints()` (17)
and `Throwable.printStackTrace()` (6). A separate diagnostic identified
an unavailable static method owner in ten other archives. Nine reference
Nokia `DeviceControl` and one references CLDC `java.lang.Byte`.

Local runtime `32979fb` prints `Throwable.printStackTrace()` to the
guest `System.err` with the virtual description and the stored creation
frames. Frame lines include the method's bytecode PC. Original fixtures
verify fresh-process restore at the output boundaries and confirm that
`System.out` stays separate. Formatting, strict all-target Clippy and
763 locked offline tests passed on Windows MSVC.

All seven archives with a first unresolved `printStackTrace()` call
advanced. Four now need `Canvas.serviceRepaints()`, one needs
`RecordStore.enumerateRecords(...)`, one needs `Object.wait()`, and one
needs `Form(String, Item[])`. Production and diagnostic probes agreed on
all 94 results. The same Canvas replayed 360 ticks and completed pause,
resume and destroy after fresh-process restore. The remaining 93 archives
stop during preparation. `RecordStore.enumerateRecords(...)` (27) and
`Canvas.serviceRepaints()` (21) remain the most frequent first unresolved
calls.

Local runtime `f500b9a` supports `Form(String, Item[])`. Its original
MIDlet fixture checks initial item order and independence from later array
writes, constructor faults without partial item ownership, and fresh-process
recovery. Alert and List constants now take their fixed heap identities
before standard streams are allocated. An Alert fixture verifies those
constants alongside guest `System.err` across restore. Formatting, strict
all-target Clippy and 763 locked offline tests passed on Windows MSVC.

The archive that first stopped on the Form constructor now enters `Active`
and shows a Form with one text field and two commands on its first tick.
It stayed active through a 240-tick probe, accepted a text edit and command
activation, and passed fresh-process checkpoint recovery and the
pause/resume/destroy cycle. The previously verified Canvas also remained
active during the 240-tick probe. Production and diagnostic runs agreed
on all 94 results. Two archives now run in this cohort and 92 still
stop during preparation.

Local runtime `aeb8710` implements the MIDP `Sprite(Sprite)` copy
constructor and the CLDC 1.1 `Byte` wrapper. Original guest fixtures verify
independent Sprite frame state, copied mutable image pixels, Byte range
checks and parsing, and fresh-process recovery for both bindings.
Formatting, strict all-target Clippy and 764 locked offline tests passed on
Windows MSVC.

In the 94-archive cohort, both archives that first needed the Sprite copy
constructor now reach `RecordStore.enumerateRecords(...)`, the first unresolved
call for 29 archives. The archive that first needed `Byte` now reaches
`Object.wait()`. Production and diagnostic probes agree on every result.
Two MIDlets reach `Active` and remain active through 240 ticks. The other 92
archives stop during preparation.

Local runtime `bc1a68a` binds solid and dotted strokes for lines, rectangles,
rounded rectangles and arcs. An original guest fixture checks clipping,
invalid-style rejection and stroke state after a fresh-process paint
restore. Three archives passed their previous `Graphics.setStrokeStyle()`
blocker and reached RMS enumeration. Formatting, strict all-target Clippy
and 766 locked offline tests passed on Windows MSVC.

Local runtime `5456b0d` adds synchronous `Canvas.serviceRepaints()` with
nested paint and recovery, and `RecordStore.enumerateRecords(..., false)`
with guest filter and comparator callbacks, cursor operations, rebuild and
recovery during a callback. Live enumeration updates remain open.
Formatting, strict all-target Clippy and 771 locked offline tests passed on
Windows MSVC.

In a startup probe limited to three ticks, 16 of the same 94 MIDlets reached
`Active` without a runtime fault. Eleven of the 14 new launches previously
stopped at RMS enumeration and three at `Canvas.serviceRepaints()`. Eight
showed non-background pixels or visible controls. Another 75 stopped in
preparation, one failed in its constructor and two failed during startup.
`StackMapTypeMismatch` was the most frequent preparation failure (24).
Production and diagnostic outcomes agreed for all 94 archives.

Local commit `17852e6` fixes reading the runtime class of a guest object
after its superclass constructor returns. This also fixes the default
`Object.toString()` when called from that constructor. Eight focused tests
passed, including fresh-process recovery in the Object description fixture.
All three archives that failed during construction or startup at
`5456b0d` reached `Active` with `17852e6`. The whole 94-archive rerun
at that revision produced 19 active sessions after three ticks. Ten showed
non-background pixels or visible controls. The other 75 stopped in
preparation. Seventeen of the active sessions exhausted the third tick's
instruction budget.

One newly admitted Canvas MIDlet was also exercised across 12 ticks with
queued key input and pause, resume and destroy. The original run and a fresh
process restored from its first visible frame produced a matching frame
checksum and identical final checkpoints. Gameplay and broad compatibility
remain to be verified.

Local runtime `ccafeaf` checks legacy StackMap reference compatibility
using inferred-to-declared assignability. The historical CLDC rule lets
class references match interface declarations. The verifier still infers
and checks execution state independently. An original regression accepts
an interface declaration and rejects a concrete type that the inferred
value cannot satisfy. Formatting, strict all-target Clippy and 772 locked
offline tests passed on Windows MSVC.

All 24 archives that previously reported `StackMapTypeMismatch` reached
`Active` by the third tick. The same 94 archive hashes were checked.
The total rose to 43 active sessions, 27 with non-background pixels or
visible controls. Thirty-eight active sessions exhausted their third
tick instruction budget. The other 51 archives stopped in preparation.

Two newly admitted Canvas MIDlets, one from each affected interface
cohort, completed 60 ticks of a replay with queued input, pause, resume
and destroy. Each recovered in a fresh process with a matching frame
checksum and byte-identical final checkpoint.

Local commit `e4c6e35` adds StringBuffer character reads and replacements,
range and single-code-unit deletions, and signed long insertion.
The original fixture checks capacity, a retained surrogate, caught
index faults and immutable String copies after fresh-process recovery.
All eight focused StringBuffer tests and strict focused Clippy passed.

Local runtime `21326c3` binds Sprite-to-Sprite collision, in bounds-only and
pixel modes, and `defineCollisionRectangle`. The original fixture tests
visibility, the eight transforms, frame selection and copying a custom
rectangle across a fresh-process restore. Image and TiledLayer collision
overloads remain open. Sprite programs select a new checkpoint profile
because the object layout has changed. A real MIDlet that previously
stopped at Sprite collision restored its initial scheduler checkpoint
byte-for-byte in a fresh process with the Large heap profile.
Formatting, strict all-target Clippy and 776 locked offline tests passed
on Windows MSVC.

Five additional archives reached `Active` with the Sprite and StringBuffer
increments, bringing the same three-tick cohort to 48 of 94. Two still
had `startApp()` pending at tick three. One showed a Canvas by tick 15 and
remained active at tick 30. The other stopped on an image allocation limit
at tick 9. A newly admitted Sprite MIDlet also hit an image allocation
limit after its first visible frame.

Local commits `9909754` and `752e385` add explicit `Error` and
`NoClassDefFoundError` constructors and admit `Timer` construction in
protected ranges. Separate focused suites verified retained error
messages and traces, timer behavior and fresh-process restore.
The one archive that progressed from Sprite collision to
`NoClassDefFoundError(String)` and then to protected Timer construction
reached `Active` in a targeted rerun, with `startApp()` still pending at
tick three. The other 93 archives were not rerun at `752e385`.

The local Large heap profile at `fbfdba7` allows up to 8 MiB of live decoded
image data. The Legacy and Expanded budgets and the per-image limit remain
at 4 MiB. Allocation and checkpoint restore enforce the same profile budget.
An original fixture retained 4.5 MiB of images and restored them in a
separate process without a checkpoint format change.

The same 94 archives were rerun at `fbfdba7`. At tick three, 49 were
`Active`, including 46 that completed `startApp()`. 29 had shown a frame.
The two applications previously stopped by image pressure both reached tick
120 with visible Canvas output and no pending lifecycle operation. In
separate runs, each restored its first visible frame in a fresh process,
replayed 60 ticks with a key tap, and then paused, resumed and destroyed.
Frame sequence hashes and final checkpoint bytes matched between the original
and restored runs. These bounded headless runs did not measure gameplay
coverage or real-time performance. Formatting, strict all-target Clippy and
776 locked Rust tests passed at `fbfdba7`.

In a separate class-admission check, the same local revision rejected an
integer operand at `areturn` when preparing a malformed variant of an original
fixture from its class bytes. This is the condition that failed on the
[separate audit candidate](https://github.com/H3nb/Kilox/actions/runs/45538411260).

Local revision `31f3004` binds `String.valueOf(Object)` in closed class
bundles. An original fixture verifies null input, String identity, guest
override results and exceptions, and fresh-process restore after the override
updates a field. Formatting, strict all-target Clippy, and 777 locked Rust
tests passed.

The same 94 archives produced 50 `Active` states at tick three, including
47 completed `startApp()` calls. The other 93 outcomes matched the previous
revision. The newly admitted MIDlet first drew a Canvas at tick four and
remained active through tick 120. A separate run restored that first visible
frame in a fresh process and replayed 60 ticks with a key tap, pause, resume
and destroy. Frame sequence hashes and final checkpoint bytes matched.

Local revision `644d435` accepts a complete final manifest header or
continuation at EOF when matching an untrusted MIDlet suite. The generic
archive parser still requires the final line terminator. Formatting, strict
all-target Clippy, and 25 focused tests passed, covering package integrity,
JAD matching, property precedence, launch and heap profile restore.

The same 94 unmodified archives yielded 52 `Active` states at tick three,
including 49 completed `startApp()` calls and 31 with visible output. The
two newly admitted MIDlets displayed Canvas output at tick one and were
still active at tick 120. Each restored that first visible frame in a fresh
process and replayed 60 ticks with input, pause, resume and destroy. Frame
sequence hashes and final checkpoint bytes matched. The other 92 three-tick
outcomes were unchanged.

A private link diagnostic identified `com.nokia.mid.ui.DeviceControl.setLights(int,int)`
as the first missing method owner for nine remaining archives. Six different
archives fail the historical identifier policy because they declare a field
with a Java keyword as its name. An experimental run accepting that name
advanced three to `Active` at tick three, including one with `startApp()`
still pending. The executable identifier policy remains unchanged.

Local revision `82dcb72` binds the Nokia screen backlight request, checks
the light ID and level, and retains the requested brightness in checkpoint
state for the presentation host. Its original fixture checks invalid argument
exceptions and fresh-process restore. All nine packages previously blocked
at this binding progressed to a later preparation check. Eight reached a
non-returning bytecode cycle, and one reached protected-constructor access.

Local revision `0ea92ab` accepts in-bounds cyclic methods and keeps the
fallthrough check. The same 94 archives yielded 61 `Active` states and 58
completed `startApp()` calls at tick three. Nine additional MIDlets became
active, including one whose cycle was already reachable before the
backlight binding. All nine displayed Canvas output by tick 75 and were
active at tick 120. The 84 other three-tick outcomes outside the ten
changed archives matched the prior baseline.

One of three targeted Canvas replays restored in a fresh process and matched
60 ticks of frame hashes, input, pause, resume, destroy and final checkpoint
bytes. The other two received `InvalidObjectGraph` when checkpointing the
first visible frame. A private diagnostic located one rejection in the
throwable trace root check. Formatting, strict all-target Clippy and 780
locked Rust tests passed at `0ea92ab`.

Local revision `8aade11` handles `MIDlet.platformRequest` through an explicit
host adapter, with guest-visible errors and fresh-process restore coverage.
The host retains approval and execution of external requests. Suite
preparation now shares the GCF exception class across both bindings and
accepts protected-constructor calls within the same runtime package.

At tick three, 68 of the same 94 archives were `Active`, 64 had completed
`startApp()`, 32 had displayed a frame, and 26 were blocked during preparation.
Six additional MIDlets became active through `platformRequest` and one through
the constructor fix. One other archive advanced to a later unresolved method.
All three newly active MIDlets selected for longer runs displayed Canvas output
by tick 18 and were still active at tick 120.

The two previously rejected Canvas checkpoints now accept throwable traces
rooted in guest Java threads. Both restored in a new process and matched frame
hashes and final checkpoint bytes across 60 ticks, key input, pause, resume
and destroy. Rustfmt, strict all-target Clippy and 48 focused Rust tests passed
on this revision. These runs measure startup and bounded replay. Gameplay,
broader checkpoint coverage and MIDP conformance remain to be tested.

Local revision `3bf4620` admits normal guest access to the concrete Canvas
callback defaults. The original GameCanvas key callback invokes the inherited
default and completes fresh-process replay. One previously blocked archive now
reaches the static synchronized method check, where preparation still stops.
Rustfmt, strict all-target Clippy and 28 focused Rust tests passed on this
revision.

Local revision `1ebf5bb` adds recoverable live RecordEnumeration updates
for store mutations, including serialized guest filter and comparator callbacks.
An original suite restores a suspended update in a fresh process. The three
MIDlet heap profiles also round-trip checkpoint images containing live RMS
enumeration and Sprite state in a program with HTTP enabled. Rustfmt, strict
all-target Clippy and 215 unit and focused integration tests passed.

Of the eight archives whose first failure is a declared field type, four
refer to `TiledLayer`, two to `LayerManager`, one to `TextBox`, and one
to `java.lang.Runtime`. These counts describe preparation and do not measure
which methods or interactions the applications reach.

A constant-pool import scan shows `Sprite.setFrame` in 78 archives,
`Sprite.paint` in 76, `Hashtable.get` and `put` in 77 each, and
`Vector.removeElement` in 39. Runtime reachability remains unverified.

The seven declared-field preparation failures report the same first types
under the legacy and expanded profiles. The four MIDP 2.0 packages require `SensorConnection`,
`VideoControl`, `Graphics3D`, and `World`. The three MIDP 2.1 packages require
`Formatter`, `EGL10`, and `APDUConnection`. These are separately defined JSR
types at the field admission boundary.

The two pairs previously held at
`TimerTask` still first need M3G `World` and AMMS `MediaProcessorListener`.

The six packages previously blocked by size contain 236–1,096 classes and
609,222–2,515,446 uncompressed class bytes. All six now reach or pass
hierarchy resolution under the normal MIDlet limits. The MIDP 2.0 package that
previously needed `ByteArrayInputStream` now reaches
`javax.microedition.io.Connection`. Its class metadata also references
`Connector.open`, `StreamConnection` and the file connection APIs.

The [project plan](project-plan.md#1-purpose-and-success) defines runtime
acceptance for CLDC 1.1 and MIDP 2.1. The
[specification-use review](https://github.com/H3nb/Kilox/issues/43) remains open.

## Integrated private baseline — 2026-11-12

At this documentation review baseline, private `H3nb/J2ME-VM-handoff` `main` is `5e9afeb20325b44f8556e63093854632b42d3a3f` (Kilox crate rename). Its reviewed [post-merge CI](https://github.com/H3nb/J2ME-VM-handoff/actions/runs/43239466306) passed formatting, strict Clippy and Cargo tests; check the latest head before using that result as evidence.

The following are **bounded integrated experiments**, not completed Java ME profiles:

- Class-file and JAR/JAD input, selected guest execution, VM-owned frames and objects, supported arrays, limited exceptions, UTF-16 Strings and partial class-library operations.
- Virtual scheduling, monitors, callbacks, timers, host requests, pause and execution-rate control.
- Headless sessions, bounded MIDlet lifecycle, Canvas/display, CPU drawing, PNG, records, resource streams and input timeline.
- Versioned VM/session checkpoint and recovery exercised in distinct OS processes, including host event and UI cases. Host bitmap text exists, but guest `Font` calls are not implemented.

**Still outside accepted scope:** full CLDC verification, general class loading/initialization, complete Java ME/CLDC libraries and MIDP UI/suite management, broad game compatibility, arbitrary save states or rewind, Android/JNI and JIT. A core snapshot does not capture every host resource or external effect. Green Rust tests are not a Java ME conformance claim.

The unfinished `codex/guest-byte-array-output` branch is **not** integrated into private `main`. It has unresolved intrinsic field-layout and restore-validation questions. Inspect the actual branch and [dated handoff](../HANDOFF.md) rather than treating its draft tests as acceptance. The [public specification-use issue](https://github.com/H3nb/Kilox/issues/43) also remains a publication/rights review boundary.

Next work should follow current assignments and source, reproduce the relevant failure, preserve clean-room and recovery contracts, and verify changes before integration. The [project plan](project-plan.md) describes intended outcomes, not accepted gates.

## Historical public-upstream snapshot — examined 2026-11-06

The following snapshot describes public `H3nb/J2ME-VM` `main` at `d9a878a58eb227dc5589555dcc00c1272be72925`. It predates integration into the private handoff and is retained for provenance, not as today's feature inventory.

### Implemented on public upstream main at that checkpoint

- **G1 structural class-file reader:** bounded CLDC-era class-file parsing, not a bytecode verifier ([PR #1](https://github.com/H3nb/J2ME-VM/pull/1)).
- **Partial G2 execution proof:** validated limited integer opcodes, locals, branches and stepping; nested/recursive **same-class** `invokestatic`, descriptor-aware lookup and VM-owned frames ([PR #3](https://github.com/H3nb/J2ME-VM/pull/3), [#16](https://github.com/H3nb/J2ME-VM/pull/16), [#23](https://github.com/H3nb/J2ME-VM/pull/23)). [PR #29](https://github.com/H3nb/J2ME-VM/pull/29) bounded repeated method lookup work.
- **Original fixtures and bounded research:** independently authored test inputs and provenance ([PR #11](https://github.com/H3nb/J2ME-VM/pull/11), [#20](https://github.com/H3nb/J2ME-VM/pull/20)); reference/exception prerequisites remain *research*, not executable support ([PR #31](https://github.com/H3nb/J2ME-VM/pull/31)).
- **WP05 concurrency contract:** a **proposal only**, referencing separate unpublished local experiments, with no concurrent runtime implementation on public `main` ([PR #34](https://github.com/H3nb/J2ME-VM/pull/34), [contract](wp05-concurrency-contract.md)).
- **Host-independent package and raster primitives:** bounded ZIP entry reads with payload validation and stored-entry alignment support, main JAR manifest attributes, and an owned ARGB raster with clipping and overlap-safe copies ([PR #36](https://github.com/H3nb/J2ME-VM/pull/36), [#37](https://github.com/H3nb/J2ME-VM/pull/37), [#38](https://github.com/H3nb/J2ME-VM/pull/38), [#39](https://github.com/H3nb/J2ME-VM/pull/39)).

The last examined [post-merge main CI](https://github.com/H3nb/J2ME-VM/actions/runs/42151718467) passed for `d9a878a`.

### Not implemented on public upstream at that checkpoint

On public main, no full CLDC `StackMap` verifier, general class loader/resolver, class initialization, object heap, general reference semantics, exception propagation, MIDP runtime, virtual thread scheduling, complete VM checkpoint/restore, rewind, Android integration, or game compatibility claim. The [architecture](architecture.md), [plan](project-plan.md) and [validation gates](validation-plan.md) describe goals and hypotheses, **not completed capabilities**.

### Public-upstream constraints recorded then

- **[Implementation-use review](https://github.com/H3nb/Kilox/issues/43):** historical specification implementation-use basis remains unresolved. Final/version-specific CLDC technical clauses and terms are also not fully authenticated; former [#12](https://github.com/H3nb/J2ME-VM/issues/12) being closed **does not** establish N01 clearance. [PR #32](https://github.com/H3nb/J2ME-VM/pull/32) records official acquisition routes, not permission or final technical verification.
- **Issue [#33](https://github.com/H3nb/J2ME-VM/issues/33):** bounded local typed-reference/Object experiment. Do **not** publish or merge that experimental runtime work before the applicable contract/rights review. Check the Issue and its current owner before resuming.
- **Next:** advance the specific standards/rights evidence needed for dependent public VM behavior; in parallel, pursue genuinely independent authorized work such as original fixture quality or bounded validation. Avoid unneeded coordination PRs and speculative implementation paths.

**Continuity:** The [documentation map](README.md) identifies owning contracts. Current Issue/PR contents and live GitHub results supersede these dated pointers. For a completed increment, update this page **only** if supported capability, a material blocker or priority has changed; GitHub already retains the full merge and CI history.

## Historical local experiments before private handoff integration

The local experiment at `ee217a4b5de8feb2fa94ee99098768c25bf06d42` runs
explicit roots or a concrete class's no-argument constructor from a JAR in
an isolated headless session. The host can read
package resources and use the session-owned raster, records, and virtual
input timeline. It can dispatch a due key to a prepared public instance
callback, passing the signed code into guest bytecode. The callback has a
fresh activation ID and uses the existing guest receiver. The host can
prepare callbacks that are unreachable from the launch roots and start
them in independent contexts alongside the fixed slots. Prepared
guest code can call project-owned services to read and write integer
records, set raster pixels, read host-opened package streams, and suspend
its context on a virtual timer or pure host request. See the
[session image contract](architecture.md#experimental-headless-session-image),
[scheduler contract](wp05-concurrency-contract.md), and
[host boundary](wp04-host-feasibility-contract.md#synchronous-session-owned-services).

An original host probe read a project-defined class attribute from a fixture
manifest with two bytes of ZIP alignment padding, passed it to the
constructor-launch API, and observed an inherited callback update the
resulting object. Profile-specific suite selection and JAD reconciliation
remain open.

The local UTF-8 JAD reader preserves case-sensitive names and trims space
and tab around values under explicit byte and attribute bounds. In a private
corpus of 163 descriptors it parsed 152, rejected five for duplicate names
and six for invalid line syntax. The descriptor can open a caller-supplied
JAR after checking its declared byte length and the name/version/vendor
identity in the CRC-checked manifest. This accepted 113 pairs in the same
corpus. Eight had a size mismatch, three an identity mismatch and 20 an
invalid manifest. Other failures included missing metadata and unsupported
archive format; two descriptors had no sibling JAR. URL/version syntax,
profile and entry selection, signatures and installation remain open.

The session image binds the exact JAR through SHA-256 and captures the
scheduler, raster, records, clock, and queued input. A fresh process restored
a 1,060-byte image taken after a guest record write and before its read.
It continued the callback with the same trace and pixel value (41).
Editing the saved record to -17 changed the guest's subsequent pixel
write. A rejected pixel call preserves its operands, PC, and session data.

Version 4 also saves the open stream cursors and the next stream ID. An
847-byte image taken after the first guest read resumed in a fresh process
with the same trace, second byte (17), and EOF. A third process restored
the image with the saved cursor rewound to zero. Its next reads yielded
255 and 17. Restore rejected a cursor beyond the entry length without
changing the active session. A previously captured version 3 image also
resumed with its original trace.

Three processes exercised an image with three pending timers and a
completed peer. A fresh process reproduced the step trace and completed
contexts in order 2, 1, 3. Editing context 1's saved deadline moved it
ahead of context 2. Checked tests also cover equal deadlines registered
in reverse slot order, rejection of duplicate registration sequences,
and rejection of deadlines beyond the allowed delay or clock horizon.

An 848-byte image captured two pending host requests and a completed peer.
A fresh process reserved callback identities and replayed the same guest
trace when the host completed the second request first. Editing the
second saved argument changed only its result from 17 to 25. Checked tests
cover binding rotation, rejection of stale or duplicate tokens, and an
invalid request sequence rejected before identity reservation. The earlier
timer image also continued with its original ordering.
Fresh-process probes for the current runtime preserved a cancelled context
while failing another request, and preserved a monitor owner and queued
peer while the owner awaited completion. Both pairs ended with identical
guest images. A saved token-13 image resumed after upgrade to token 14.

A token-15 image preserved two independent callbacks on the same receiver,
one waiting for a timer and one waiting for a host result. A fresh process
matched the producer's step trace and final image. Changing the saved
host argument changed its field from 23 to 7 while the timer still wrote
10. Retiring both contexts preserved the fixed constructor slot and the
next activation ID. Checked tests cover the 64-context bound and reject
reordered independent IDs before reserving callback authority.

The host can pause the session or drive it at a configurable rate with
explicit elapsed time and instruction budgets. A two-process probe paused
at virtual time 6 ns. The producer resumed at 200%, and a fresh process
restored while paused at 50% and resumed explicitly. Both reached 10 ns
with byte-identical final guest state. Checked tests also cover fractional
budgets, time overflow, and input and host response retention during pause.

An original callback fixture reused the constructor's receiver for an
explicit enter, suspend, enter and close sequence. A second activation on
the same slot was rejected while the first callback waited for a timer.
After a fresh-process restore, a paused session resumed at 200% and
completed the same sequence as the producer at normal speed. Both reached
12 ns, kept one object and wrote identical 881-byte final images. The
callbacks are public fixture methods selected by the host. The fixture
uses the local `imul` instruction to record callback order as 123124. The
same fresh-process result was verified with a separately compiled version
45.3 JAR. A 45.3 branch fixture with a legacy `StackMap` still fails
execution preparation after structural parsing.

A separate original 45.3 fixture declares protected callbacks, including
an inherited method and a protected final method. The same sequence
restored in a fresh process, retained one object, and ended with trace
123124 and byte-identical 1,501-byte images. Checked tests reject private
and static host callbacks, guest calls to protected members, and overriding
an inherited protected final instance method. General MIDlet lifecycle
management and the remaining MIDlet class library APIs remain open.

Typed callback arguments select a distinct `(Z)V` overload and preserve its
boolean argument across a timer wait and restore. An original fixture
checks both false and true, then calls the integer overload and starts an
independent boolean callback. Fresh-process continuations matched 808-byte
final images at 10 ns, with traces 231 and 132 respectively.

An original subclass fixture initialized its direct superclass through a
protected constructor, then set its own field through an inherited method.
Every checked instruction boundary before constructor completion rejected
checkpointing and receiver publication. A fresh-process callback restore
kept one object with base value 7 and child value 16, matching the producer's
939-byte final image. Protected constructor launch and peer allocation
remain unsupported.

An optional MIDlet bootstrap mode constructs an original 45.3 subclass of
`javax.microedition.midlet.MIDlet` and prepares the three protected lifecycle
hooks for explicit host activation. A three-process probe restored an active
`startApp` frame, completed a host-selected hook sequence with trace 1214 or
1213 for the two `destroyApp` boolean values, then restored the completed
fixed-context image again. Both continuations matched 983-byte final images
and retained one receiver. Checked tests cover pause and scaled execution,
constructor-only and independent-hook restore, protected platform namespaces,
guest MIDlet creation rejection and checksummed identity downgrades. This is
bootstrap and hook execution. The [execution contract](wp02-execution-contract.md#local-midlet-bootstrap)
owns its admission limits.

The local `MidletRuntime` controller now orders construction, start, pause
and destroy on that same receiver, preserving transition timing and pending
operations through its own versioned checkpoint envelope. Separate-process
continuations from pending start, pause and both destroy forms matched
1,003-byte final images. Start/pause RuntimeException fixtures also restored
pending unconditional cleanup, with traces 13 and 123. Checked tests reject
inconsistent lifecycle metadata, overloaded/unrelated hooks and extra MIDlet
instances before replacing a paused target, retain its rate controls and
recover a faulted controller from a valid image. Callback
exception traces now pass the same root eligibility check as callback
activation. A complete suite AMS remains pending; see
the [controller contract](wp05-concurrency-contract.md#local-midlet-lifecycle-controller).

The optional MIDletStateChangeException bootstrap now supports transient
start refusal and conditional destroy refusal, including a guest exception
subclass. The same receiver can retry start; destroy(false) keeps its prior
state and destroy(true) completes even when the hook changes its parameter
local. Completed destroy refusal images retain the original request in a v2
lifecycle envelope. New runtime-17 bundles and earlier runtime-16 images
continued in fresh processes; checked tests reject checksummed outcome and
runtime downgrades before target mutation. String-message exception constructors and broader class-library APIs
remain unavailable.

Guest `notifyPaused`, `notifyDestroyed` and `resumeRequest` now update the
owned lifecycle synchronously, including superclass calls. A v3 lifecycle
image retains pause/destruction notifications, pending hooks, resume interest
and completed-destroy intent. Separate-process continuations preserved the
same final images and did not repeat a destroy hook after self-destruction.
Checked tests cover final-method admission, null/AMS failure timing, profile
and flag rejection, and unsupported checked exceptions after self-destruction.
Notification programs use runtime 18; older 16/17 programs keep their earlier
profiles. Interface-dispatched notifier calls remain unsupported.

Local CPU graphics now retain clip/translation/color and draw bounded RGB
data, solid lines/rectangle outlines or transformed image regions, with overlap-safe mutable-image copies
and separate nearest-neighbor presentation. These Rust APIs are integrated
with the local source tree. The bounded offscreen guest binding below now
owns Image/Graphics identities and checkpoints; true distinct-resolution
rasterization, shaders and 3D/vendor APIs remain open. The [graphics contract](graphics-lcdui-contract.md) owns that boundary.
The local backend also includes shared Nokia ARGB/integer pixel operations
and owned mutable/immutable images with alpha-preserving composition. Guest
Nokia objects and their additional state remain pending; the
Nokia API mirror's authenticity/use basis remains unresolved as documented
in that contract.

The local typed heap also owns int[], byte[] and char[] with stable aliases,
zero initialization, signed byte and unsigned char access, and catchable
null/bounds/negative-size faults. The [array execution subset](wp02-execution-contract.md#local-primitive-array-execution-subset)
and [wire-8 extension](wp04-host-feasibility-contract.md#primitive-array-checkpoint-extension)
own the limits and recovery rules. Char-array helpers and post-collection
checkpoints continue in separate processes. Int arrays back the bounded LCDUI
readback below; broader LCDUI and resource APIs remain separate work.

Typed execution also supports int/long bitwise AND, OR, XOR and all three
shift forms. Shift distances retain Java masking and int typing, including
for long operands. The [execution contract](wp02-execution-contract.md#local-bitwise-and-shift-operations)
owns these arithmetic rules and their unchanged frame/checkpoint format.

Closed bundles admit typed constructor arguments and same-class `this(...)`
delegation, preserving references, long local words and completion of the
outermost allocation. The [closed-bundle contract](wp02-execution-contract.md#w21-bounded-closed-class-bundle)
owns exact constructor lookup and the remaining access/snapshot limits.

Typed execution admits dense and sparse integer switches, including shared
case targets and fallthrough. The
[switch execution contract](wp02-execution-contract.md#local-integer-switch-dispatch)
owns payload/target validation, execution and recoverable frame boundaries.

Typed execution admits `checkcast` and `instanceof` over the closed class and
interface hierarchy and admitted primitive arrays. Failed casts produce a
catchable ClassCastException with the original fault PC. The
[reference-check contract](wp02-execution-contract.md#local-reference-type-checks)
owns null handling, verifier narrowing, eager-resolution limits and recovery.

Typed integer execution now includes signed division/remainder, int negation,
long multiplication and 16-bit stack narrowing. Zero divisors raise a catchable
ArithmeticException with its original guest fault PC. The [arithmetic contract](wp02-execution-contract.md#local-integer-arithmetic-and-narrowing)
and [codec capability](wp04-host-feasibility-contract.md#arithmetic-fault-checkpoint-capability)
define this unpublished subset and its preserved failure/recovery boundaries.

Host callback activation also accepts exact two-int and Graphics-reference
signatures, including inherited protected methods. Graphics arguments are
validated against the owned heap before activation; these remain explicit
host callbacks on offscreen images; the Canvas controller below separately
owns screen leases and event dispatch.

The standard System.arraycopy signature now copies those primitive arrays,
including overlap and validated failure paths. Typed helper calls use the
existing local-word budget rather than a separate three-parameter cap.
Original wide static/virtual/interface calls and arraycopy continuations run
and restore; the owning execution and codec contracts above define this
unpublished subset. This is not the complete System class or a general
native library interface.

The local LCDUI subset now executes standard offscreen Image factories,
Graphics acquisition, retained color/translation/clip, fillRect and
fillRoundRect, plus readback into the guest int[] heap. Exact pixels, target
references and state survive validated restore and detached forks. Original fresh-process
continuations cover drawing, caught native faults and generic/MIDlet callbacks.
The byte-array Image factory now decodes bounded PNG data into immutable
pixels, with range/fault checks and GC preflight. Separate processes restore
before/after the factory and after caught native faults. PNG loading from
`InputStream` also preserves a suspended guest read across restore. The
resource-name factory and baseline JPEG remain open. The
[graphics contract](graphics-lcdui-contract.md#bounded-guest-imagegraphics-binding)
defines this partial binding.

A three-process probe launched one object from the original
`session-archive.jar` through its constructor, activated an inherited
callback, and saved a 3,736-byte image. A fresh process recovered the same
receiver and continued at the saved callback PC. Both runs finished with
one object, one constructor invocation, and an inherited field value of
-17. A third process rejected an image whose launch object named a different
class with the same field layout and valid checksums, then completed its
original constructor. Checkpointing begins only after successful construction.
The updated runtime also restored the earlier token-10 static-launch image
with its original callback trace.

A separate [host record slot](architecture.md#isolated-host-record-slot)
persists records across ordinary restart without restoring VM or raster
state. On Windows, an independent four-process probe rejected a competing
opener, preserved the committed file after a controlled exit before rename,
and loaded the successful retry from another fresh process. Checkpoint
restore leaves the committed file intact. Power-loss durability and shared
storage remain open.

On Windows MSVC, formatting, locked Clippy, locked build, unit/integration
tests and one compile-fail doctest passed. The session JAR uses original
fixtures with [recorded provenance](../tests/fixtures/README.md).

This branch is unpublished and has no GitHub CI. General class loading,
class initialization, array kinds beyond int[]/byte[]/char[], the CLDC class library, Thread/Runnable,
and wait/notify remain open. Manifest/JAD selection, guest resource lookup,
complete MIDlet/suite lifecycle, full LCDUI coverage and guest RMS operations
remain pending. Public acceptance still requires the standards/use basis in issue #30.

### Local Canvas/display increment

The unpublished runtime executes an original MIDlet with a guest Canvas,
constructor-time dimension queries, inherited size/show/paint/key/hide
callbacks and a VM-owned opaque logical screen. Repaint coalescing, fresh
paint Graphics, timer/host suspension, queued input, foreground authority and
expired Graphics use have bounded executable checks. UI startup stays in
background until AMS start or an explicit host grant; guest selection cannot
override a host denial. The host screen accessor is read-only for UI sessions.
The [graphics contract](graphics-lcdui-contract.md#bounded-canvasdisplay-controller)
and [screen codec](wp04-host-feasibility-contract.md#canvas-screen-and-ui-checkpoint-capability)
define the exact subset and policies.

Separate producer/restorer processes continue first paint, clipped repaint
and foreground-show suspensions to identical final lifecycle/session bytes
and pixels. Invalid UI graphs are rejected atomically before host authority
reservation. CPU drawing remains at logical resolution; presentation/output
size remains separate. No vendor 3D, shader, M3G or Mascot Capsule capability
is implied. serviceRepaints, general high-level UI, fonts, dynamic resizing and
full CLDC class-library coverage remain open. Local GC now reclaims unreachable
records under object/payload pressure with monotonic IDs and explicit-ID
checkpoints; the heap remains bounded at 64 live records. Cyclic garbage,
retained aliases and post-collection timer/paint recovery have original checks.
The [execution contract](wp02-execution-contract.md#explicit-heap-identities)
owns roots and limitations. These local checks do not establish device/game
compatibility, full MIDP, public CI or resolution of issue #30.


The local String slice now binds four UTF-16 constructors, immutable String
operations and ldc/ldc_w literals. Lazy canonical identities and explicit intern
membership survive GC and bounded core/session restore; char-array construction
copies its input and preserves unpaired code units. A separate 1 MiB String
payload budget composes with existing arrays/images. Original guest fixtures
and different-process continuations cover these boundaries; the [library
coverage](cldc-library-coverage.md#local-utf-16-string-binding-and-backend) owns
the exact subset and unsupported Object/initialization/encoding behavior.

An [original MIDlet composition fixture](../tests/midlet_composition_tests.rs)
combines interned Strings, PNG creation, Canvas painting and key-triggered
repaint. Separate processes restore with paint active before and after the
factory, then produce identical pixels and complete lifecycle/session images.
Target-side pause freezes execution/input/time, while a 250% host rate advances
the same queued key through fractional virtual-time scaling. This checks the
composition of the admitted APIs and state profiles; high-level LCDUI, guest
streams and the broader CLDC/MIDP runtime remain incomplete.
