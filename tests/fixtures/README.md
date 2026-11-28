# G1 original class-file fixture

In `manifest.json`, `source_sha256` identifies UTF-8 source normalized to LF,
so it matches the committed Git blob independent of checkout line endings.
When the exact original compiler input bytes are known, `compiler_input_sha256`
records that raw-byte digest separately; it may use different line endings.

- Class: `compiled/MinimalClass.class`, 171 bytes, version **48.0** (Java 1.4).
- Source: `java/MinimalClass.java`, independently authored for this project; **GPL-3.0-only**.
- Compiler: Eclipse Compiler for Java **3.26.0**, executed using Java 21. Compiler binary is **not redistributed**.
- Rebuild: `java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -d tests/fixtures/compiled tests/fixtures/java/MinimalClass.java`.
- SHA-256: `2b86770edc7dcb28515c361627b73030873ed2291c7123671b6d1bf461a73a49`.
- Preverification: **none**; G1 proves structural reading, not CLDC `StackMap` verification.
- Expected observation: `answer()I` Code contains `bipush 42; ireturn`; not executed.
- Contract: JVMS Second Edition §§4.1, 4.4, 4.6, 4.7, plus CLDC 1.1 legacy class-file format range.

The class is built entirely from our Java source, not copied from an SDK or emulator. Do not regenerate this binary on CI; review binary, checksum and source changes together.

`AppPropertyMidlet.class` is an original MIDlet fixture for descriptor and
manifest property lookup. Its small compile-only MIDP declarations are kept
under `java-app-properties/` and are not included in the test package.

```text
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -warn:none -d target/app-property-fixture-classes tests/fixtures/java/AppPropertyMidlet.java tests/fixtures/java-app-properties/javax/microedition/midlet/MIDlet.java tests/fixtures/java-app-properties/javax/microedition/midlet/MIDletStateChangeException.java
copy target/app-property-fixture-classes/apppropertyprobe/AppPropertyMidlet.class tests/fixtures/compiled/AppPropertyMidlet.class
```

ECJ 3.26.0 JAR SHA-256 is
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`.
The original class is 926 bytes, class-file version 48.0, without
preverification. Its SHA-256 is
`681100bf58deca450f73f224f903ccf714eead11cb155aab2e79e7e60a5d21db`.
The MIDlet source hash (UTF-8, LF) is
`5a5761f5ae584941d8f6a1ec0af4740e1285fd5497d4026f5cbbd53e75e00804`.
The compile-only MIDlet declaration hash is
`b0ebf60d6e9e420484c6b7aedbf12eb8f67d76bb0ae9cab919733fa9de22ddb5`;
the exception declaration hash is
`9dc72c11da80a341c24b457b7aff6cc5d06cfadf57d00c7eacfa3c8b2093d88e`.
The Rust test builds the JAR and JAD in memory and checks MIDP 2.0
`getAppProperty` precedence through both virtual and `super` calls, exact
descriptor case, manifest fallback and cross-process restore identity.

## Original package-container fixture

`package-archive.zip` combines the original `MinimalClass.class` with two
original text resources and a directory marker. The generator and fixture
contents are GPL-3.0-only. Rebuild with
`python tests/fixtures/generate_package_archive.py`. The recorded build used
Python 3.14.4 and zlib 1.3.1.zlib-ng. The 730-byte archive SHA-256 is
`79ea89088803eac651ccb3d27c53fe59c5e69fb836a6835a85a4ccf5122b5ac1`.
The stored class must match the source fixture byte for byte and the
DEFLATE text must match the generator's original payload. The streamed
headers exercise data descriptors. Tests derive malformed variants in
memory from this same archive.

`session-archive.jar` packages the eight original W21 class fixtures with
a stored four-byte ARGB seed `80 44 22 11`. All payloads are GPL-3.0-only.
Rebuild with `python tests/fixtures/generate_session_archive.py` using the
same recorded Python and zlib versions. The 3,268-byte archive SHA-256 is
`01aeeaa361ee0dfbe5fc3f13f57bbd3583cd30330439907de0f7d6d9ff788c15`.
Its ordered roots resume at a nested call, return 47 and 7, and keep the
surface words seeded by the resource. Tests also change the resource and
regenerate its ZIP CRC to exercise exact package identity.

`service-archive.jar` contains two original GPL-3.0-only class fixtures for
the project-owned synchronous service probe. Both are class version 48.0
without preverification. ECJ 3.26.0 compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`.

```text
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -d target/service-fixture-classes tests/fixtures/java/SessionServiceProof.java tests/fixtures/java/org/j2mevm/probe/SessionServices.java
python tests/fixtures/generate_service_archive.py target/service-fixture-classes
```

| Original fixture | Source SHA-256 (UTF-8, LF) | Class SHA-256 |
| --- | --- | --- |
| `SessionServiceProof` | `53d869f4c335199eb873e7f74d72dee47fd9a6f436030d9c59c826c7fbfae90f` | `fb3d9e625b353f1090712011d11230433e8b8926af33755353aa95d51bbb3848` |
| `org/j2mevm/probe/SessionServices` | `92f828018ead7c4abb8fcefa58ba98e91c9e992cd4e3dd454953490871bbf343` | `d1eb5206fac2141ea8a78d3df82fd6a8231ca0830990bbf422c56816981fb1b6` |

The 849-byte JAR SHA-256 is
`e1d916fc176887dd3b347cf0523617bd5d8b172e0b02111a20c423aab37ab721`.
The boot root returns 7 after writing record 1 and pixel (1, 0). A key
callback writes its argument to the record and then reads it to set the
pixel. The invalid-pixel root attempts a negative coordinate and must fail
before mutating its operands or session data.

`resource-streams.jar` uses two original GPL-3.0-only classes compiled with
the same ECJ version and class format as the service probe. Its deflated
two-byte payload contains `ff 11`. The guest callback reads 255, 17, and
-1, then closes the stream. Rebuild with the recorded Python and zlib versions.

```text
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -d target/resource-stream-fixture-classes tests/fixtures/java/ResourceStreamProof.java tests/fixtures/java/org/j2mevm/probe/PackageStreams.java
python tests/fixtures/generate_resource_streams.py target/resource-stream-fixture-classes
```

| Original fixture | Source SHA-256 (UTF-8, LF) | Class SHA-256 |
| --- | --- | --- |
| `ResourceStreamProof` | `86f9d5fe83ae884b0f3fb7aad6fd71a34fcfb57c4c0e8ba724ed0c05b806bddf` | `9b453e915bc935d48e876f18ac5e2ec9bb891d453ff5a505863990e893b4f380` |
| `org/j2mevm/probe/PackageStreams` | `45cadd5c41cf8cc1ad385790e472629197fcf60ab78d02d197eee553d4d1884b` | `e538966797c67b661b6b9db42b202923e30504591b6d5fb1792e67d4bd6fba6d` |

The 832-byte JAR SHA-256 is
`fca1c7cc69e0c3a81d38707fc61701d4ce9dcdbe1e0cd818666070c5a987bc33`.

`session-timers.jar` contains two original GPL-3.0-only classes compiled with
the same ECJ version and class format as the service probe. The delayed
roots return 10, 20, and 30, while the zero-delay peer returns 40 before
virtual time advances. Rebuild with the recorded Python and zlib versions.

```text
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -d target/session-timer-fixture-classes tests/fixtures/java/SessionTimerProof.java tests/fixtures/java/org/j2mevm/probe/SessionClock.java
python tests/fixtures/generate_session_timers.py target/session-timer-fixture-classes
```

| Original fixture | Source SHA-256 (UTF-8, LF) | Class SHA-256 |
| --- | --- | --- |
| `SessionTimerProof` | `ab63844edd0c7f881bb8856115eefe3033a7348614b9e07bebd85bfd8164302d` | `df65648dbd8aeb62af5a2b5ac7af2b4e5d51703ea9fb4292b694a4d28f36fd63` |
| `org/j2mevm/probe/SessionClock` | `0c249237476eb4818e733d279e571dc9236417c576b4134ec6f1cd9343e8bbdf` | `d4da592acdf71a81a423b245b98daf5daddf0ad33a506ad6069a4ed1a23fa45d` |

The 686-byte JAR SHA-256 is
`ddedd247840aae1db975eb5448e3d49504ea5c4c061002ca44aca993ad99c7e5`.

`session-host.jar` contains two original GPL-3.0-only classes compiled with
the same ECJ version and class format as the service probe. The first root
waits for 7 above a `long` operand and returns 23. The second waits for -3
and returns 17. The peer returns 40 before either request completes.

```text
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -warn:-unused -d target/session-host-fixture-classes tests/fixtures/java/SessionHostProof.java tests/fixtures/java/LockedHostProof.java tests/fixtures/java/ConstructingHostProof.java tests/fixtures/java/org/j2mevm/probe/SessionHost.java
python tests/fixtures/generate_session_host.py target/session-host-fixture-classes
```

| Original fixture | Source SHA-256 (UTF-8, LF) | Class SHA-256 |
| --- | --- | --- |
| `SessionHostProof` | `b9d227470174f2116c1b99d1410f782b0de976276824bda71f66407dc2c374f0` | `f224966d07a85971ccec1ff11075bdc196e9206f893f446e0b659c53e1366d19` |
| `org/j2mevm/probe/SessionHost` | `c553e068cd75a7e86895d6f021bc4f52df34bd0c151558d48af70dead841d398` | `53f11b0b3e40f9985c0ae048ccfb4fa5d1b1be96383fba931b4268d4295f7eb0` |
| `LockedHostProof` | `f0aff516deabba7fe93977659db1d70649db22b31f03acde01e9f41d551ee48e` | `11124131842f9aa1e59badf987c9e1740c7127bd4bf1944f71cbe2449e33af6f` |
| `ConstructingHostProof` | `5e196986c3895a9d2b342201f79e213fb51ad8c64cf067089fe22f17ca93b2d8` | `a41da2462db803a506339e70f2c06ade3ddb5cc76ae6bbd3afd1cde1b2128469` |

The 667-byte JAR SHA-256 is
`8010000f8c16de77bf94b1259faf369c5b0ba091ce730d5559c461f67c623b93`.

`session-host-guards.jar` packages the two guard fixtures with the same
`SessionHost` declaration. An ordinary host completion returns 9 and
releases the contended monitor, allowing the peer to return 40. The
constructor completes with an instance field of 11. Termination while
either request is suspended must preserve its frame and state. The
1,039-byte JAR SHA-256 is
`0c165f6174f883d839aa4246a081b6dcac7a4b95038323cb60f8467193f58537`.

`independent-callbacks.jar` combines an original GPL-3.0-only class with
the previously recorded `SessionClock` and `SessionHost` declarations.
Two callbacks share the constructed receiver. One saves 23 after an Echo
completion and the other saves 10 when the virtual clock reaches 10 ns.

```text
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -warn:-unused -d target/independent-callback-fixture-classes tests/fixtures/java/IndependentCallbackProof.java tests/fixtures/java/org/j2mevm/probe/SessionClock.java tests/fixtures/java/org/j2mevm/probe/SessionHost.java
python tests/fixtures/generate_independent_callbacks.py target/independent-callback-fixture-classes
```

The `IndependentCallbackProof` source SHA-256 (UTF-8, LF) is
`da8343e4561963e8fb3ddebfd4efd266dea9fa7cca8248da43e8ba4f09cc7a8d`.
The class SHA-256 is
`d3e4908234b8b606a0ca5919d5b6a0eb82638f885ecbf21f694808ac17229e03`.
The 1,029-byte JAR SHA-256 is
`75fc46df25c506eb2cc882bcfcc1dea4ad687af641011129567c0c1b3dd19f99`.

`callback-sequence.jar` combines the original GPL-3.0-only
`CallbackSequenceProof` with the recorded `SessionClock` declaration. An
explicit enter, suspend, enter, close sequence updates one receiver's
integer field to 123124. Each enter appends digit 1 before a timer and 2
after it. Suspend appends 3 and close appends 4. Each append multiplies the
existing field by 10 before adding the digit.

```text
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -warn:-unused -d target/callback-sequence-classes tests/fixtures/java/CallbackSequenceProof.java tests/fixtures/java/org/j2mevm/probe/SessionClock.java
```

Package the following two class paths in order with Python 3.14.4
`ZipFile.writestr(ZipInfo(name), payload)` using its default stored
compression and timestamps. The first class is version 48.0 without
preverification. The second uses the previously recorded class hash.

| Artifact | SHA-256 |
| --- | --- |
| `java/CallbackSequenceProof.java` (UTF-8, LF) | `0b6391a72995b2648e03daaef117be8d71b1918a6132f2c0cda8d5120baad59d` |
| `CallbackSequenceProof.class` | `6ab69e6304917b34c51cefc7717719be357f4372c372bdb929a9d10039e102a0` |
| `org/j2mevm/probe/SessionClock.class` | `d4da592acdf71a81a423b245b98daf5daddf0ad33a506ad6069a4ed1a23fa45d` |
| `callback-sequence.jar` (865 bytes) | `0cef8b40e4f4d66645801e5fad72cc3c68ac5b9d4b23fb9980260ce39d2cb35f` |

`callback-sequence-45_3.jar` uses the same sources and packaging. Rebuild
with `-1.3` in place of `-source 1.4 -target 1.4`. Both classes are
version 45.3 without legacy `StackMap` attributes.

| Artifact | SHA-256 |
| --- | --- |
| `CallbackSequenceProof.class` | `7ba53a24db5744fe8d759ef778d3619ee15f96bc6c4626fa80d540cbd9fb7ca4` |
| `org/j2mevm/probe/SessionClock.class` | `04a049a66b2f3cb1385a64b57a96447354ab4e0de757b4a2fa90b4e310f5ecdb` |
| `callback-sequence-45_3.jar` (865 bytes) | `0cc25cfbacecb4a09ce27a747204a80a0fa205c94e3ba7a5356b70da882f520c` |

The 224-byte `compiled/BundleBackground45_3StackMap.class` is built from the original
`java/BundleBackground.java` using ECJ 3.26.0 with `-source 1.3 -target cldc1.1 -g:none`.
Copy the generated `BundleBackground.class` to the fixture path. The prepared
`process` method validates its two legacy `StackMap` frames against inferred
integer locals, runs its loop and returns 7. Tests replace an offset with the
address of an instruction operand and replace an inferred integer with Top. The
modified variants fail preparation. The unmodified class SHA-256 is
`0228f46e951cb37740cc28fdd0955eb5e010eef071b8d7f5a15091d549eb5657`.

`protected-callbacks.jar` uses original GPL-3.0-only sources
`ProtectedCallbackBase.java` and `ProtectedCallbackProof.java` with the
recorded `SessionClock`. It has a protected abstract declaration, a concrete
protected override, and inherited protected callbacks. The close callback
is final. The enter, suspend, enter, close sequence produces trace 123124.
Separate static roots run guest virtual, static and superclass calls to
protected methods. The virtual path waits for the host clock before returning.

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -d target/protected-callback-classes tests/fixtures/java/ProtectedCallbackBase.java tests/fixtures/java/ProtectedCallbackProof.java tests/fixtures/java/org/j2mevm/probe/SessionClock.java
```

The compiler ran on Microsoft OpenJDK 17.0.20. Package the three class paths
in the following order using the same stored-entry recipe as
`callback-sequence.jar`. All classes are version 45.3 without preverification.

| Artifact | SHA-256 |
| --- | --- |
| `java/ProtectedCallbackBase.java` (UTF-8, LF) | `64e1de4e215dbca96ea29b3348f81ef0b3e6e63436fcb569c9d3afa5d6bef6bb` |
| `java/ProtectedCallbackProof.java` (UTF-8, LF) | `a0a469846b7f42ff40f6c69a9739b6053f4d1f1cf0fececa098db45bc9f8aa89` |
| `ProtectedCallbackBase.class` | `acb738ec592054793102ea21b1742b0f7cdc1f89c3466a12d05ca0450a15012c` |
| `ProtectedCallbackProof.class` | `5f7f3250220085c3cf1a415d6a8f94b6b59087e6c10f9c29bb4e577e381e32bc` |
| `org/j2mevm/probe/SessionClock.class` | `04a049a66b2f3cb1385a64b57a96447354ab4e0de757b4a2fa90b4e310f5ecdb` |
| `protected-callbacks.jar` (1,609 bytes) | `f6d87270b829cc46d8edf8c46c6c1e66fd6e9888d0421f93ffc2f3ac512a4ce7` |

`boolean-callbacks.jar` packages original GPL-3.0-only
`BooleanCallbackProof.java` with the recorded `SessionClock`. Its protected
`select(boolean)` waits 5 ns and appends 1 for true or 2 for false to the
integer trace. The distinct `select(int)` overload appends 3. Calling the
boolean overload with false/true, the integer overload, and an independent
boolean callback with the opposite value produces traces 231/132.

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -d target/boolean-callback-classes tests/fixtures/java/BooleanCallbackProof.java tests/fixtures/java/org/j2mevm/probe/SessionClock.java
```

Package `BooleanCallbackProof.class` and
`org/j2mevm/probe/SessionClock.class` in that order using the stored-entry
recipe above. The classes are version 45.3 without preverification.

| Artifact | SHA-256 |
| --- | --- |
| `java/BooleanCallbackProof.java` (UTF-8, LF) | `13ead2681c37f837a287d5d8ba52213da546478b32a2247ae31d0b5a74e467e8` |
| `BooleanCallbackProof.class` | `4f0033056b11bd8ff2db5cb83c304870c9f26949e677b552b0bcccb6b40fc872` |
| `org/j2mevm/probe/SessionClock.class` | `04a049a66b2f3cb1385a64b57a96447354ab4e0de757b4a2fa90b4e310f5ecdb` |
| `boolean-callbacks.jar` (826 bytes) | `6e3793f6285a0afddc188fbf02e8268f2ca5eac339812fc5d7f768dbdc33bf88` |

`protected-constructors.jar` contains three original GPL-3.0-only classes.
`ProtectedConstructorBase` has a protected constructor setting its private
field to 7. The public constructor of `ProtectedConstructorProof` calls
that superclass constructor and writes its own field as 9. A protected
callback changes the child field to 16. The base's static factory and the
constructor of `ProtectedConstructorPeer` each allocate a separate base
object in the same runtime package. The test also moves the peer to another
package to verify that its separate allocation is rejected there.

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -d target/protected-constructor-classes tests/fixtures/java/ProtectedConstructorBase.java tests/fixtures/java/ProtectedConstructorProof.java tests/fixtures/java/ProtectedConstructorPeer.java
```

Package the three class paths below in that order using the stored-entry
recipe above. The compiler ran on Microsoft OpenJDK 17.0.20 and produced
version 45.3 classes without preverification.

| Artifact | SHA-256 |
| --- | --- |
| `java/ProtectedConstructorBase.java` (UTF-8, LF) | `9d2ce6a3de6038060a6946f6ac0d6fd20e40e0c23167c7328c788131490a7596` |
| `java/ProtectedConstructorProof.java` (UTF-8, LF) | `4c2da790e32d0ce35950aa5463c5a638ac4d18078012698179227bbcc674ee7c` |
| `java/ProtectedConstructorPeer.java` (UTF-8, LF) | `eee17aafd5222dd06c41a985445fbf477725d90b260d090e32d1c2a5338a0930` |
| `ProtectedConstructorBase.class` | `cc713e10a5d8dca4fdb1a35ec9fdabac57e5a3a8335d32f985f746cbff0bb118` |
| `ProtectedConstructorProof.class` | `3fe501a8208b6214d77062cbd349845d640e600c6064cc80d31d271c37221c0c` |
| `ProtectedConstructorPeer.class` | `040d77c2af44c3d81f71b7802678cc913cad31387f07e3fd49b4497610e93e05` |
| `protected-constructors.jar` (1,121 bytes) | `fcb2f07714d49f5f40086718a86c67a36f48e2f3dffef26ef66b0354c3a0a2d9` |

`constructor-unwind-45_3.jar` is an original exception-unwinding fixture for
guest constructor calls protected by a caller's catch handler. It covers an
unpublished receiver whose constructor throws after `super()`, a receiver
published from its own constructor after `super()` returns, and a nested
user-defined superclass that publishes the receiver and throws before its
subclass constructor returns. A separate `super(failArgument())` path throws
while evaluating the superclass argument, before that constructor is invoked.
The Rust test checks catch results, escaped-reference identity and fields,
checkpointing while the catch caller remains active, fresh-process recovery,
and absence of a partial alias in the argument-failure case.

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:none -d target/constructor-unwind-classes tests/fixtures/java/ConstructorUnwindProof.java
python tests/fixtures/generate_constructor_unwind.py target/constructor-unwind-classes
```

ECJ 3.26.0 (`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) ran on
Microsoft OpenJDK 17.0.20. The source is UTF-8 with LF line endings. The JAR
contains only the eight original classes, stored in explicit order with the
fixed 1980-01-01 timestamp; all are version 45.3 and are not CLDC-preverified.
Source, class, and archive hashes are recorded in `manifest.json`.

The fixture follows the constructor and exception-handler model in the
[JVMS Second Edition §§3.9 and 3.10](https://docs.oracle.com/javase/specs/jvms/se6/html/Overview.doc.html)
and Chapter 6 `new`/`invokespecial` definitions. This compiler output and its
tests are evidence for the stated guest observations, not CLDC verification or
a claim of Java ME conformance.

## WP02-W2 source fixtures (Issue #6; not yet CLDC bytecode fixtures)

Both new Java files are independently authored for this project and licensed
`GPL-3.0-only`. They use only language primitives; no SDK, library, JAR, emulator
source, or proprietary assets were copied. Each intentionally exposes one public
static `evaluate(int)` method; a Java compiler also generates an unused default
constructor. The expected values below follow the Java `int` and control-flow
rules, **not** the current Rust execution implementation.

| Source | Method and independently derived results | Coverage intended for a later WP02 slice |
| --- | --- | --- |
| `java/LocalArithmetic.java` | `evaluate(x) = 2*x + 2` modulo 2^32, interpreted as signed `int`; inputs `5 -> 12`, `-3 -> -4`, `2147483647 -> 0` | Integer parameter/local loads and stores, addition, subtraction, return, overflow |
| `java/BranchLoop.java` | `evaluate(-2) -> 0`, `evaluate(0) -> 0`, `evaluate(2) -> 1`, `evaluate(3) -> 0`, `evaluate(5) -> 7` | Zero iterations, signed comparison, both conditional paths, loop back-edge, local increment, return |

The branch loop starts `counter` at zero, adds each value except that `2`
subtracts one instead, and stops when `counter` reaches `iterations`. For
nonpositive inputs it returns zero. For nonnegative `iterations`, `counter`
never overflows before the terminating comparison. These are guest-observable
method results, **not guaranteed compiler instruction sequences**.

**Normative trace:** [JVMS Second Edition §3.6](https://docs.oracle.com/javase/specs/jvms/se6/html/Overview.doc.html)
(method frames and locals); [Second Edition instruction descriptions](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html)
(`iload`, `istore`, `iinc`, `if_icmp*`, `iadd`, `isub`, `ireturn`), and
[branch instructions](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc5.html).
These establish signed comparisons, local-variable operations, and 32-bit
integer wraparound. CLDC 1.1/1.1.1 class admission and legacy `StackMap`
requirements are **unresolved** pending W1 (Issue #5).

### Compilation status and reproducibility

A local **diagnostic-only** compile succeeded using OpenJDK `javac 21.0.12.1`:

```sh
mkdir -p /tmp/wp02-w2-diagnostic
javac --release 8 -g:none -d /tmp/wp02-w2-diagnostic \
  tests/fixtures/java/LocalArithmetic.java \
  tests/fixtures/java/BranchLoop.java
javap -classpath /tmp/wp02-w2-diagnostic -v -c LocalArithmetic BranchLoop
sha256sum /tmp/wp02-w2-diagnostic/*.class
```

This produced **52.0** classes, which are **not accepted by the G1 reader's
45.x–48.0 input range**. The loop class also contains a modern `StackMapTable`,
**not** a CLDC legacy `StackMap`. These 52.0 binaries are deliberately **not
committed** and do not enter `manifest.json`. Their diagnostic-only SHA-256
values for the stated `javac` command are:

- `LocalArithmetic.class`: `ed0ea44992b3f9c3495dbb7ca905e837012a6757c0b20ed248b40e8a90fb3980`
- `BranchLoop.class`: `a55cc8e30b558c2b3f794112c9f40eed6bb58fdb1dff06853312bd9236883444`

For a **48.0 candidate** using the compiler already documented for
`MinimalClass.java`, the intended command is **not yet executed**:

```sh
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none \
  -d tests/fixtures/compiled \
  tests/fixtures/java/LocalArithmetic.java \
  tests/fixtures/java/BranchLoop.java
```

That compiler is unavailable in this session. Before admitting any generated
48.0 binaries, separately inspect actual method code/class version, establish
binary distribution rights, record new SHA-256 values in the manifest, and
resolve the W1 CLDC preverification/`StackMap` acceptance boundary. **No new
fixture was executed by `j2me-vm` or verified for CLDC.**

### Verified Java 1.4 (48.0) compiler output for W2 sources

The coordinator independently built the *already committed, unchanged* W2
Java sources with **ECJ 3.26.0** used as a private offline compiler (on OpenJDK
21.0.12.1). Source files were checked byte-for-byte against their GitHub Git
blob SHA before compilation. Neither ECJ, the SDK bundle, nor any Java ME API
implementation is included in the repository.

```sh
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none \
  -d tests/fixtures/compiled \
  tests/fixtures/java/LocalArithmetic.java \
  tests/fixtures/java/BranchLoop.java
javap -classpath tests/fixtures/compiled -v -c LocalArithmetic BranchLoop
sha256sum tests/fixtures/compiled/{LocalArithmetic,BranchLoop}.class
```

| Binary | Version | Size | SHA-256 |
| --- | --- | ---: | --- |
| `compiled/LocalArithmetic.class` | 48.0 | 189 bytes | `01595ac71eb2b433c650548aef6e199b2416cf0961d876cb88847f1ceef78e30` |
| `compiled/BranchLoop.class` | 48.0 | 201 bytes | `75492454cf4457f8b700b4874ea9c63235da345dfeb9c79364ad89f9b9abe827` |

The binaries contain only classes generated from the project's GPLv3-only
sources; they are suitable as **G1 structural parser fixtures** and candidate
inputs for future explicitly bounded G2 experiments. **Not CLDC-preverified:**
neither method's control-flow safety nor legacy `StackMap` admission is proved.
The existing experimental `IntProgram` does not support these `evaluate(I)I`
methods and is **not** claimed to execute them.

The previous `javac --release 8` hashes above remain diagnostic-only and
must not be mistaken for these committed 48.0 binaries.

## WP02-W6 invocation fixtures (Issue #19)

`NestedStaticCalls.java` and `RecursiveStaticCalls.java` are independently
written, GPL-3.0-only Java 1.4 fixtures, compiled with ECJ 3.26.0 to verified
48.0 class files. See [invocation-w6.md](invocation-w6.md) for independently
derived expected results, bytecode/constant-pool inspection, SHA-256,
reproduction commands and precise positive/negative test recipes.

**These are not CLDC-preverified classes** (no legacy `StackMap`). This
fixture-only change neither enables `invokestatic` in `IntProgram` nor proves
an interpreter execution result, CLDC verification or G2 completion.

## WP02-W9 source candidates (Issue #26)

`ReferenceIdentity.java` and `ExceptionIdentity.java` are original source
fixtures for the W10-W12 reference and exception experiments. See
[reference-exception-w9.md](reference-exception-w9.md) for independently expected
results and original 48.0 compilation evidence; the local execution boundaries
are in the owning execution contract below.

### WP02-W10 `ReferenceIdentity.class` (local execution experiment)

The focused reference-identity experiment now executes the original
`ReferenceIdentity.java` fixture as a 48.0 class file. ECJ 3.26.0
(`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) built
the class with `-source 1.4 -target 1.4 -g:none`. The compiler binary is not
redistributed. The output is 323 bytes, has SHA-256
`457827a5674af9fcc245baa61a13ba6c8b34198db3145e9930aaa2ec086fedce`, and has
no fields, interfaces, class attributes, `<clinit>`, `StackMap` or
`StackMapTable`. The exact command and expected behavior are recorded in
[`manifest.json`](manifest.json).

This binary is a narrow execution regression for alias/reference-return/null
identity and the Object constructor path. It is **not CLDC-preverified** and
does not validate the legacy `StackMap` gate, full loading/linking/class
initialization, or public runtime acceptance. W10 did not include guest
exception propagation; see the W12 slice below.

### WP02-W11 `ThrowableIdentity.class` (local execution experiment)

The local Throwable experiment executes the original `ThrowableIdentity.java`
fixture as a version 48.0 class file. ECJ 3.26.0 (`v20210609-0549`, compiler
SHA-256 `ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
built it with `-source 1.4 -target 1.4 -g:none`. The compiler binary is not
redistributed. The output is 428 bytes, has SHA-256
`158ECC4C42B752BBB91BE95A5803A1EF729196866E3A75AC340F8843D0DA622A`, and
contains no fields, interfaces, class attributes, `<clinit>`, `StackMap` or
`StackMapTable`. It tests identity across separate Throwable allocations,
aliases, null, and same-class helper calls. The exact command and expected
result are in [`manifest.json`](manifest.json).

This fixture is **not CLDC-preverified**. W11 itself did not exercise `athrow`
or handlers. The experiment's internal logical trace is inspected by Rust
tests; that does not establish a public Throwable API implementation or CLDC
runtime acceptance.

### WP02-W12 `ExceptionIdentity.class` (local exception experiment)

The local exception experiment executes the original `ExceptionIdentity.java`
fixture as a 48.0 class file. ECJ 3.26.0 (`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) built it
with `-source 1.4 -target 1.4 -g:none`; the compiler binary is not
redistributed. The class is 353 bytes with SHA-256
`fcc6795c9a96d9170f28250ab6c9de4c8c5c15bef61154f340cdb011f0ae6f94`. It has
no fields, interfaces, class attributes, `<clinit>`, `StackMap`, or
`StackMapTable`. Reproduction and the expected behavior are recorded in
[`manifest.json`](manifest.json).

The normalized committed source is 663 bytes with SHA-256
`c8785b44bfa08a498020589513f038b329573902bee79a69c56cdb932c8816e2`.
The original 689-byte ECJ input used CRLF line endings and has raw-byte SHA-256
`cef9f54f98b08be2d44617ad8c08622a9cf7bfd31e3599e8cb2fc91fe28ae6f6`.

The fixture returns `0` after catching one Throwable locally and again in its
caller after `rethrow(Throwable)V`; both handlers observe the same VM-owned
identity. Its table entries are `[8,10) -> 10` and `[18,22) -> 24`, each
catching Throwable. It exercises explicit non-null `athrow` and caller lookup
at invoke PC 19. Since the source ranges are disjoint, a separate mutated-class
Rust test overlaps the rows to verify table-order selection. Rust tests also
cover handler stack clearing, malformed boundaries, uncaught identity, and the
atomic host failure for `athrow null`.

This is a local feasibility slice, not general Java exception semantics. The
fixture is **not CLDC-preverified** and does not validate CLDC `StackMap`,
general loading/linking, implicit exceptions, NPE construction for `athrow null`,
Java thread uncaught-exception behavior, or public runtime acceptance.

### WP02-W13 `GuestStateGraph.class` (local guest-state experiment)

`GuestStateGraph.java` is the original GPL-3.0-only source fixture for the
bounded guest-state experiment. ECJ 3.26.0 (`v20210609-0549`, compiler
SHA-256 `ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
compiled it with `-source 1.4 -target 1.4 -g:none`. The compiler is not
redistributed. The 903-byte class is version 48.0 with SHA-256
`71f273310b3ac9302ee579d41cc7e633e8ab20b2ab395beaa9a3e3207c7e0cbd`; the
source hash, command, and exact class hash are recorded in `manifest.json`.
The source hash there is over UTF-8 text normalized to LF (the committed Git
blob); a separate digest records the original compiler-input bytes, which had
a CRLF final terminator.
The fixture has no interfaces, class attributes, `<clinit>`, `StackMap`, or
`StackMapTable`.

The Rust execution test runs `evaluate()I` to result `0`, stops before
`finish(LGuestStateGraph;LGuestStateGraph;LGuestStateGraph;)I` at PC 0, and
inspects the original argument IDs, static root/counter, and instance link and
payload values. Another test checks default instance slots after `new` but
before the distinct `dup` and constructor steps. Constructor tests verify the
stepped Object/guest chain, local-0 replacement safety, and that a helper throw
does not complete an abandoned guest allocation. Fresh machines start with
independent static state.

This is a local execution experiment, not general class loading, class
initialization, CLDC preverification, full exception semantics, or public
CLDC/MIDP acceptance. It does not establish snapshot/restore semantics beyond
the separate W14/W15 bounded images described in the checkpoint and host
contracts. Its field, opcode, constructor,
inspection, and host-failure limits are in
[`docs/wp02-execution-contract.md`](../../docs/wp02-execution-contract.md).

### WP03 `CheckpointState.class` (local boundary and identity fixture)

`CheckpointState.java` is an original GPL-3.0-only auxiliary fixture compiled
with the permitted offline ECJ 3.26.0 (`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) using
`-source 1.4 -target 1.4 -g:none`. The resulting 305-byte class is version
48.0 with SHA-256
`7748e67f0962a2874844cdee9bb8b2c77d06a90e0fc2802366121c8ca8d89387`; exact
source and compiler-input hashes are in [`manifest.json`](manifest.json).

The `evaluate()I` / `helper(I)I` path supplies a nonempty suspended caller
stack prefix, an initialized value in a verifier-unusable local, and a callee
local changed after its original argument was consumed. A second valid static
`()I` entry in the same class protects entry-name binding. It exercises
checkpoint validation of prepared control-flow facts, not guest field or heap
semantics. It is a raw 48.0 class fixture, **not CLDC-preverified**.

### WP04 `HostRequest.class` (local synthetic host-boundary experiment)

`HostRequest.java` is an original GPL-3.0-only fixture compiled with the
permitted offline ECJ 3.26.0 (`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) using
`-source 1.4 -target 1.4 -g:none`. The compiler is not redistributed. The
class is version 48.0, 413 bytes, and has SHA-256
`3dfcc87efd19eb8ce792cb4e335a9c267fb58226194e0c0baa6015c3335487e8`. Its
committed UTF-8/LF source is 508 bytes with SHA-256
`c03d6cbf8996484e5da36e7519c5f0beae3e41696fa76cc3feda08734d2746f7`.
The exact command and artifact metadata are in [`manifest.json`](manifest.json).

Rebuild the source-generated fixture with the already-authorized compiler:

```sh
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none \
  -d tests/fixtures/compiled tests/fixtures/java/HostRequest.java
```

The fixture declares the synthetic `hostEcho(I)I` and
`unsupportedResource(I)I` native boundaries. `evaluate()I` exercises an
integer operand-stack prefix and returns 12 under the controlled echo result;
`twice()I` makes equal requests with distinct logical sequence values; and
`evaluateUnsupported()I` demonstrates the explicit active-resource checkpoint
refusal. W18's `longPrefix()I` leaves a category-2 `5L` beneath the pending
`hostEcho(7)` call, checkpoints it, and resumes with return value 12 under a
fresh host identity. These are project test bindings, not Java ME APIs and not
claims about real host services. The A/B/C process proof and callback limits are in the
[WP04 host contract](../../docs/wp04-host-feasibility-contract.md).

The fixture is **not CLDC-preverified**. This experiment does not establish
native-library compatibility, CLDC/MIDP runtime acceptance, production host
resource recovery, or the separate specification implementation-use terms.

### WP05 `SchedulerProof.class` (local scheduler backend fixture)

`SchedulerProof.java` is an original GPL-3.0-only fixture compiled with the
permitted offline ECJ 3.26.0 (`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) and
Microsoft OpenJDK 17.0.20 using `-source 1.4 -target 1.4 -g:none`. The compiler
is not redistributed. The 982-byte class is version 48.0; source/compiler-input
and class hashes are in [`manifest.json`](manifest.json). It is **not
CLDC-preverified**.

The ordered four-root run `reader`, `thrower`, `publisher`, `busy` verifies a
single shared method table, volatile integer state, deterministic 32-instruction
rotation, independent return/uncaught outcomes, and the aggregate object limit.
The process proof captures after 44 instructions while `publisher` is selected
with 28 instructions remaining, ready IDs `[4, 1]`, `thrower` already uncaught,
`reader` still at PC 0, and the saved result/flag set. Producer A closes the
image and exits before B starts in a new process; B must reproduce A's global
continuation. C restores the same image with its saved result changed to 99 and
the reader must observe 99.

The separate `objectReader` / `objectPublisher` roots publish one constructed
guest object through a volatile guest-reference field and read its payload from
the shared heap. Their version-7 checkpoint preserves the reference and object
field before the reader consumes it. Separate `frameLimit` checks cover
aggregate frame exhaustion and a valid checkpoint with suspended caller PC 5
and callee PC 0. The finite `helperResult` root checkpoints with three nested
frames, including caller operand prefix `5`, restores the same continuation,
and returns `5`. `allocateUntilLimit` returns 65 after unreachable objects are
collected, without spending the selected scheduler quantum. The separate
`GcProof.retainAll` fixture exercises live-object exhaustion. A checkpoint
immediately after `new` is refused while the allocation is
uninitialized.

This is a private launch-plan backend experiment, not Java `Thread` or
`Runnable` support. Volatile reads and writes follow the project's single
instruction order; the CLDC memory-model crosswalk and specification-use terms
remain unresolved. No CLDC verification, MIDP runtime, certification, or
compatibility claim follows.

### W18 `LongValueProof.class` (bounded category-2 execution)

`LongValueProof.java` is an original GPL-3.0-only fixture compiled with the
permitted offline ECJ 3.26.0 (`v20210609-0549`, JAR SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) using
`-source 1.4 -target 1.4 -g:none`. The 1,187-byte class is version 48.0 with
SHA-256 `7902054c49df1933f3c465cdbbbe23b45fec25be297e43cac734b33d92f9c1fe`.
The committed UTF-8/LF source is 2,311 bytes with SHA-256
`1ed9a130a3f046e965c0fb6389431f88e9425bc8b6d23fc0e919428e2b18d2c7`.
Compiler and source hashes are also recorded in [`manifest.json`](manifest.json).

The fixture checks signed overflow, negation, `i2l` sign extension, narrowing,
comparison, odd-slot and mixed-parameter helper calls, `dup2`/`pop2`, long
static and instance fields, and a long local and suspended-caller stack value
through v7 checkpoint restore. It returns 42 from its arithmetic root and
`0x5566778f` from the checkpoint root. It is **not CLDC-preverified**; these
are bounded VM execution and codec cases, not a full verifier or CLDC
conformance result.

### W18 `LongSchedulerProof.class` (long scheduler checkpoint)

`LongSchedulerProof.java` is an original GPL-3.0-only fixture compiled with
permitted offline ECJ 3.26.0 (`v20210609-0549`, JAR SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) using
`-source 1.4 -target 1.4 -g:none`. The 412-byte class is version 48.0 with
SHA-256 `1bcf87ab7b05137909458657605c1528f7065a6dfa102aa6da882a2e2e5701e5`.
The committed UTF-8/LF source is 817 bytes with SHA-256
`05f492c1d5096067a6897ad3c3840f176e5c6df58062bdf854be1fcbd5011f5e`.

Its ordered `reader`, `publisher`, and `busy` roots share `volatile long`
publication state. Fresh-process A saves a partial-quantum publisher state;
after A exits, B reproduces the same continuation. C restores a valid-checksum
image with only the saved long's high bits changed and the reader observes the
new full value. This is deterministic scheduler evidence, not Java
`Thread`/`Runnable` or a broader Java memory-model claim. The class is **not
CLDC-preverified**.

### Checked I/O and Throwable description fixture

`IoExceptionProof.java` is an original GPL-3.0-only guest fixture. Compile it
with the verified offline ECJ 3.26.0 JAR (SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) using
Microsoft OpenJDK 17.0.20:

```text
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -warn:-serial -d target/throwable-description-classes tests/fixtures/java/IoExceptionProof.java
copy target/throwable-description-classes/IoExceptionProof.class and IOExceptionMessageOverride.class to tests/fixtures/compiled/
```

The outputs are original version 48.0 guest classes; no platform class file is
packaged. The source SHA-256 (UTF-8, LF) is
`546e0b1027987f789f60dbb9ea62232b87909e133cb91c95b75d6cbf8fa5297f`.
`IoExceptionProof.class` is 1,224 bytes with SHA-256
`9af85ef6c3fd4983c02322f6df9d9e8b3b6c1154c1a69de14b0903ea53c2b30d`;
`IOExceptionMessageOverride.class` is 321 bytes with SHA-256
`e055d0eb06e87d81dba483e73670bdef7182928da7d9c26728cffd5d00b276b1`.

The `describe()I` root checks runtime class names, null, empty and nonempty
messages, and the inherited `Throwable.toString()` call to a guest virtual
`getMessage()` override. The Rust test checkpoints while that override is
suspended before its side effect, restores in a separate process, and verifies
the side effect occurs once. These are bounded execution and checkpoint
results, not CLDC verification or conformance. See the exact recipe and
expected results in [`manifest.json`](manifest.json) and the public
[CLDC 1.1 Throwable API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Throwable.html).

### W19 `GuestExceptionProof.class` (fixed guest exceptions and null faults)

`GuestExceptionProof.java` is an original GPL-3.0-only fixture compiled with
permitted offline ECJ 3.26.0 (`v20210609-0549`, JAR SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) and
Microsoft OpenJDK 17.0.20 using `-source 1.4 -target 1.4 -g:none`. The
1,917-byte class is version 48.0 with SHA-256
`470a069178bc94e404cb5355ce2503e2cb3ce318023676917dabf359cc6d0773`.
The committed UTF-8/LF source and compiler input are 4,222 bytes with SHA-256
`14857c7a158ba726e810716d078e435bc12d309fb0b805c4b4aebfe716ae5280`.
The compiler command and hashes are in [`manifest.json`](manifest.json). The
class is **not CLDC-preverified**.

The fixture exercises the fixed exception superclass constructors, alias
completion, trace capture after a Guest constructor, ordered catches and
transitive assignability, and a reference join at `Exception`. It checks
implicit NPE dispatch for null `athrow`, `getfield`, and long-valued
`putfield`; the last verifies category-2 receiver handling. Its singleton v7
checkpoint retains a caught NPE's class and fault trace. Scheduler roots cover
uncaught-context isolation and sharing an NPE graph across restore. A separate
allocation-cap case checks atomic failure when implicit exception creation
cannot reserve an object. These are bounded VM execution and checkpoint cases,
not a full verifier or Java exception-library implementation.

Normative basis: JVMS Second Edition §§3.10 and 4.9.2 and chapter 6
`athrow`, `getfield`, and `putfield`; official CLDC 1.1 Throwable, Exception,
RuntimeException, and NullPointerException API contracts. These historical
sources do not resolve final CLDC text or specification-use terms. The fixture
does not establish CLDC compatibility, certification, or rights clearance.

### CLDC 1.1 `Throwable.printStackTrace()` slice

`ThrowablePrintStackTraceProof.java` is an original GPL-3.0-only fixture that
constructs an `IOException` in `raise()`, catches it in `answer()`, and calls
only `printStackTrace()`. Its constant pool does not mention `System` or
`PrintStream`, so preparation must provide the standard error stream for the
Throwable API call. ECJ 3.26.0 (`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) on
Microsoft OpenJDK 17.0.20 compiles it using `-1.3 -g:none -warn:-unused
-warn:-serial`. The resulting single class is version 45.3 and unpreverified;
no platform class files are included.

The guest test checks the `toString()` header and the stored creation trace on
`System.err`, with `System.out` remaining empty. It checkpoints after the header
and resumes in a fresh process to complete the trace. The local deterministic
frame form is `\tat <binary-name>.<method>(pc <n>)`, with the throw site first;
CLDC 1.1 leaves frame formatting implementation-dependent. This is bounded
execution and restore evidence, not CLDC preverification or conformance. The
compiler command, expected result and fixture hashes are in
[`manifest.json`](manifest.json).

### CLDC `Thread(Runnable)` Throwable trace checkpoint

`ThreadThrowableTraceProof.java` is an original GPL-3.0-only guest fixture.
ECJ 3.26.0 on Microsoft OpenJDK 17.0.20 compiles its two classes with
`-1.3 -g:none -warn:-unused -warn:-serial`; the version 45.3 output is not
preverified and packages no platform classes. Its `launch()I` starts a
`Thread` with an original `Runnable`. The Runnable catches and retains an
`IOException`, then completes. The scheduler checkpoint is captured after the
exception is retained while the Java thread is still active; a fresh process
restores and completes the same thread while preserving the stored creation
trace. The trace's outer frame is the prepared `java.lang.Thread.run()` entry,
followed by the guest Runnable frame. Source, compiler recipe and class hashes
are in [`manifest.json`](manifest.json). This is targeted execution and
checkpoint validation evidence, not CLDC preverification, conformance or
rights clearance.

### W20 `MonitorProof.class` (explicit monitor scheduling)

`MonitorProof.java` is an original GPL-3.0-only fixture compiled with the
permitted offline ECJ 3.26.0 (`v20210609-0549`, JAR SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) using
`-source 1.4 -target 1.4 -g:none`. The 1,308-byte class is version 48.0 with
SHA-256 `0541fbcb68e3be82931c8ad5d60b6d02d0259f83df9222081b964af0144da7d8`.
The committed UTF-8/LF source and compiler input are 2,479 bytes with SHA-256
`d5d2423f63d75949f712a75ffdd5adc6bc5ed69910018fce8e81b4b7cb33a6ad`.
The compiler ran on Microsoft OpenJDK 17.0.20. The command and hashes are in
[`manifest.json`](manifest.json). The class is **not CLDC-preverified**.

The test roots contend for a shared reentrant monitor, retain a blocked
`monitorenter` through v7 checkpoint/restore, then retry after release and
observe the published payload. Separate roots exercise catch-all monitor
cleanup before an uncaught NPE, NPE dispatch and graph restore for null
`monitorenter`, and a two-monitor deadlock whose all-blocked scheduler state
remains checkpointable.
This is bounded monitor execution, not Java `Thread`/`Runnable` or a fairness
claim. The terminal-with-owned-monitor refusal and FIFO wake/retry order are
project policies. JVMS Second Edition chapter 6 defines the explicit monitor
instructions; the CLDC 1.1 NPE API defines the null-fault class. The terminal
disposition for explicitly owned monitors remains
outside this experiment's claim. No CLDC compatibility, certification, or
rights clearance follows.

### W21 closed class bundle (bounded class environment)

`BundleAction.java`, `BundleBase.java`, `BundleMiddle.java`, `BundleLeft.java`,
`BundleRight.java`, `BundleFault.java`, `BundleRoot.java`, and
`BundleBackground.java` are original GPL-3.0-only sources. ECJ 3.26.0
(`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) ran on
Microsoft OpenJDK 17.0.20 with `-source 1.4 -target 1.4 -g:none`. The compiler
consumed the committed UTF-8/LF source bytes. The exact command, normalized
source hashes, source lengths, class lengths, class hashes, and expected
observations for all eight class files are recorded in [`manifest.json`](manifest.json).

The bundle exercises inherited and hidden fields, per-declaring-class static
slots, constructor chains, virtual dispatch, private and direct-super calls,
abstract interface declarations and `invokeinterface`, merged interface
references, mixed long and void calls, a guest `RuntimeException` subclass,
null invocation faults, and owner-qualified scheduler roots with the same
method name and descriptor. A checkpoint is taken during a nested instance
call with a saved caller prefix and immutable invocation receiver. These are
bounded local execution and v7 checkpoint observations, not a class loader,
class initialization, full verifier, CLDC-preverified bytecode, MIDP runtime,
or compatibility result. The class files are original compiler outputs and
are not preverified.

### CLDC 1.1 `Runnable.run()V` interface-dispatch slice

`RunnableProof.java` is an original GPL-3.0-only fixture. ECJ 3.26.0
(`v20210609-0549`) on Microsoft OpenJDK 17.0.20 compiles it with
`-source 1.4 -target 1.4 -g:none`. The compiler boot API supplies only the
public `java.lang.Runnable` signature; no host library class is included in the
closed guest bundle. Both outputs are version 48.0 and are not preverified.
The exact source and class hashes are in [`manifest.json`](manifest.json).

`dispatch()I` calls `run()V` through a `Runnable` reference. The test pauses
inside the guest implementation after its first helper changes the result to
30, checkpoints that interface-call frame, restores into a fresh VM instance,
and continues to 42. This exercises the bootstrap `Runnable` declaration,
ordinary `invokeinterface` selection, and the existing singleton checkpoint
path. It does not implement `Thread`, `Thread.start()`, guest scheduling, or
CLDC preverification and is not a conformance or rights-clearance result.

### CLDC 1.1 guest Thread scheduler slice

`ThreadProof.java`, `ThreadWorker.java`, and `ThreadAction.java` are original
GPL-3.0-only fixture sources. ECJ 3.26.0 (`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) on
Microsoft OpenJDK 17.0.20 compiles the exact UTF-8/LF source bytes with
`-1.3 -g:none -warn:-unused -warn:-serial`, producing unpreverified version
45.3 classes. ECJ's public OpenJDK boot API supplies compile-time signatures;
only the three original guest classes are packaged. The exact source, class,
and JAR hashes are in [`manifest.json`](manifest.json).

Rebuild the classes and deterministic stored JAR with an approved local ECJ
copy and Python 3:

```sh
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d tests/fixtures/compiled tests/fixtures/java/ThreadProof.java tests/fixtures/java/ThreadWorker.java tests/fixtures/java/ThreadAction.java
python tests/fixtures/generate_cldc_thread.py
```

The standalone JAR contains only `ThreadProof.class`, `ThreadWorker.class`, and
`ThreadAction.class`, in that order. `start()I` returns 42 after starting a
`Thread` subclass and a base `Thread(Runnable)`. While the worker is sleeping
for 3,000 ms and the Runnable callback has completed, `observe()I` returns 45:
worker entered (1), Runnable entered and completed (4 + 8), and worker alive
(32). After the worker wakes and both threads finish, it returns 15. `restart()I`
returns -1 until worker completion, then returns 42 only when a second `start()`
throws `IllegalThreadStateException`; an unexpected successful restart returns
-2. A caught sleep exception sets `workerFailure` for inspection.

The public API basis is the CLDC 1.1 `Thread` and `Runnable` contracts,
including `Thread.sleep(J)V`, `Thread.yield()V`, and both constructors used
here, together with `InterruptedException` and `IllegalThreadStateException`.
The bytecode slice uses JVMS Second Edition §4 class/method descriptors and
chapter 6 allocation, invocation, field-access, branch, and return instructions.
This fixture is scheduler evidence only, not CLDC preverification, conformance,
or rights-clearance evidence.

### CLDC 1.1 `Thread.currentThread()` identity slice

`CurrentThreadProof.java` contains an original two-class fixture for stable
root and started-thread identity. ECJ 3.26.0 (`v20210609-0549`, compiler
SHA-256 `ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
on Microsoft OpenJDK 17.0.20 compiles its UTF-8/LF source with
`-1.3 -g:none -warn:-unused -warn:-serial`. The classes are unpreverified
version 45.3; the manifest records source, class and archive hashes.

Rebuild with an approved local ECJ copy and Python 3:

```sh
mkdir -p target/current-thread-classes
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/current-thread-classes tests/fixtures/java/CurrentThreadProof.java
python tests/fixtures/generate_current_thread.py target/current-thread-classes
```

The JAR contains only `CurrentThreadProof.class` and
`CurrentThreadWorker.class`. `main()I` compares two root `currentThread()` calls,
collects while its identity has no guest reference, then checks priority
inheritance and identity again after a cross-process restore. The started
worker compares repeated calls with its own `Thread` object before and after
restore. A lower-priority root probes scheduler priority selection; a delayed
lifecycle check confirms the root and worker objects report dead after
termination. The fixture is original local scheduler evidence, not CLDC
preverification, conformance or rights-clearance evidence.

The package-access proof adds `access/internal/HiddenBase.java`,
`VisibleChild.java`, and `access/external/AccessCaller.java`. They are original
GPL-3.0-only sources. Microsoft OpenJDK `javac` 17.0.20 compiles them with
`-source 7 -target 7 -g:none`; `generate_access_control.py` changes only the
class-file major header from 51 to 48 so the binaries fit the bounded parser
range. These straight-line classes use no `StackMapTable` or newer bytecodes.
The fixture manifest records exact commands, lengths, and hashes. Its public
caller invokes `VisibleChild.value()I`, inherited from package-private
`HiddenBase`, and returns 42. This is original language-level test evidence,
not a conformance or implementation-use-rights claim.

## Original MIDlet construction fixture

`midlet-launch.jar` contains only `MidletCreationProof.class` and
`MidletLaunchProof.class`, in that order. The GPL-3.0-only Java sources are
original. The independently authored compilation contract in
`api/javax/microedition/midlet/MIDlet.java` supplies only the signatures needed
by these sources. Its compiled class is excluded from the JAR. Execution uses
the VM-owned bootstrap class and constructor.

Compile the committed UTF-8/LF sources with ECJ 3.26.0 on Microsoft OpenJDK
17.0.20:

```sh
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -d target/midlet-launch-classes tests/fixtures/api/javax/microedition/midlet/MIDlet.java tests/fixtures/java/MidletLaunchProof.java tests/fixtures/java/MidletCreationProof.java
```

Package the two application classes with Python 3.14.4 `zipfile.ZipFile` in
write mode, using `writestr(ZipInfo(name), compiled_bytes)` with default stored
entries and timestamps. The resulting 937-byte JAR has SHA-256
`580d09bf67b5bd7f9756726c22fabfbcd8308222f041910169d9cbbe88e40bda`.
Source, compiler and individual class hashes are in
[`manifest.json`](manifest.json). The classes are version 45.3, without CLDC
preverification or legacy `StackMap` attributes.

The launch test constructs one receiver and explicitly activates `startApp`,
`pauseApp`, `startApp` and `destroyApp`. The field trace is 1214 for false and
1213 for true. It checkpoints an active hook and checks the same continuation,
including host pause and scaled execution. The second class attempts guest
MIDlet construction, which this subset rejects during preparation. These
tests exercise the MIDP 2.0 [MIDlet API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/MIDlet.html)
signatures and constructor chain. They do not implement AMS lifecycle policy,
the remaining MIDlet APIs or a complete MIDP runtime. Specification-use rights
remain subject to issue #30.

## Original MIDlet lifecycle fault fixtures

`midlet-faults.jar` contains four `Midlet*FaultProof` application classes,
`MidletLifecycleFault` (an original RuntimeException subclass), and the
`MidletOverloadProof`/`MidletOtherHooks` admission fixtures. All seven
sources are independently authored GPL-3.0-only. They use the same original
compile-only MIDlet stub as `midlet-launch.jar`, excluded from the JAR.
ECJ 3.26.0 on Microsoft OpenJDK 17.0.20 compiles them with
`-1.3 -g:none -warn:-unused`. The full command, compiler/source/class hashes
and stored-entry packaging order are in [`manifest.json`](manifest.json).
The classes are version 45.3 and are not CLDC-preverified. The 3,240-byte JAR
has SHA-256 `d357102b1e186717987a30ba5bd8d100fb3cdaf6996b74924f44ca5ba18a79de`.

The constructor failure ends Destroyed without activating cleanup. Start
failure through the guest exception subclass schedules unconditional destroy
and produces trace 13; pause failure produces 123. A destroy RuntimeException
still ends Destroyed, with trace 13 for true or 14 for false. Tests restore
pending cleanup and terminal exception images. One in-test negative variant
changes the fault's superclass from RuntimeException to Exception to exercise
an explicit unsupported checked-exception fault and recovery from an earlier
checkpoint. No third-party class files or implementation sources are used.
The overload and unrelated receiver fixtures reject a lifecycle image that
substitutes a prepared helper with the same method name. They also retain
raw session callback and exception-trace behavior for eligible helpers.

The MIDP 2.0 MIDlet method exception contracts and package lifecycle table
are the behavior basis. These tests do not implement
`MIDletStateChangeException`, notification methods or a complete MIDP runtime.

## Original MIDlet refusal fixtures

`midlet-refusal.jar` contains `MidletCleanupRefusalProof`, `MidletRefusalProof`
and `MidletRetryException`, all independently authored GPL-3.0-only classes.
The original compile-only sources under `api-lifecycle/` declare the checked
lifecycle signatures and no-argument exception constructor needed by these
fixtures. Both API classes are excluded from the JAR. The earlier minimal
contract under `api/` remains available for the earlier fixture recipes.

ECJ 3.26.0 on Microsoft OpenJDK 17.0.20 compiles the sources with
`-1.3 -g:none -warn:-unused`. The full command, hashes and stored-entry
packaging order are recorded in [`manifest.json`](manifest.json). The classes
are version 45.3 without CLDC preverification. The 1,648-byte JAR has SHA-256
`01cf7ecda95ab0aac79aeccf4cbfeb7ad939840fd496e55e4aa923d4a537b7b0`.

The first start refuses with trace 1, then succeeds on retry with trace 11.
Destroy(false) throws a guest MIDletStateChangeException subclass, retaining
Active (trace 114) or Paused (1124). Unconditional retry ends Destroyed with
trace 1143 or 11243. The hook changes its boolean parameter local; this does
not change the original AMS flag. A separate MIDlet throws RuntimeException
from start, then MIDletStateChangeException from forced cleanup, completing
Destroyed with trace 13. Tests preserve pending/refused/completed states and
reject checksummed images whose completed request contradicts their outcome.

The MIDP 2.0 MIDlet lifecycle method contracts and the exception's public
no-argument constructor/Exception superclass are the behavior basis. These
fixtures do not establish a complete MIDP library, notification API,
certification or specification-use clearance.

## Original MIDlet notification fixtures

`midlet-notifications.jar` contains seven original GPL-3.0-only application
classes. The compile-only MIDlet contract under `api-notifications/` and the
earlier original exception contract under `api-lifecycle/` are excluded from
the JAR. ECJ 3.26.0 on Microsoft OpenJDK 17.0.20 compiles them with
`-1.3 -g:none -warn:-unused`. The compiler recipe, source/class hashes and
stored-entry order are in [`manifest.json`](manifest.json). These are version
45.3 classes without CLDC preverification. The 4,231-byte JAR has SHA-256
`86dbc86e719c34ebe2d34fbafae3494a0b6070ba883cec2cd327ea20851c440f`.

`MidletNotifyProof` records constructor resume interest, self-pauses on its
first start (trace 712), and self-destroys through a superclass call on host
retry (71213), without a destroy hook. Separate classes exercise constructor
self-destruction (9), a RuntimeException after self-destruction (1), pause
self-destruction (12), and destroy self-notification followed by MSE refusal
(13/14). A self-pause during conditional destroy preserves resume interest;
host retry and unconditional destroy finish with trace 1413. A null-receiver
class catches NPE even without an AMS context.

Original in-test method-name and thrown-class mutations check final notifier
overrides and unsupported checked exceptions. Codec tests reject notification
bits absent from the prepared program, contradictory state records, legacy
state-dropping wrappers and checksummed runtime downgrades before mutation.
The behavior basis is the MIDP 2.0 MIDlet notification contracts and package
lifecycle table. Continuing the current hook under a budget is local host
policy; these tests do not establish a complete AMS or thread shutdown.

## Original primitive-array fixtures

`PrimitiveArrayProof.java` produces `primitive-arrays-45_3.jar` for int[] and
byte[] identity, fields/calls, default values, signed bytes, array faults,
resource caps and checkpoint continuation. A maximum-size int array also
exercises a core image larger than the earlier 1 MiB bound.
`array-callback-45_3.jar` retains a byte array and two independent timer-blocked
callbacks in the generic session profile. Its SessionClock class is an
original project-private probe. The separate `array-midlet-45_3.jar` retains
an int array across a budgeted startApp hook in the MIDlet profile; it does
not use that probe. Compile-only MIDlet API declarations are excluded.

ECJ 3.26.0 compiles LF-normalized original sources with
`-1.3 -g:none -warn:-unused -warn:-serial`. The classes are version 45.3,
without CLDC preverification. The recipe, source/class/JAR hashes, expected
results and fixed stored-entry packaging are in [manifest.json](manifest.json)
and `generate_primitive_arrays.py`. Tests cover preparation, execution,
validated restore and a producer that exits before another process restores
its array-bearing checkpoint. These bounded results do not establish guest
LCDUI bindings, a CLDC library, Java ME conformance or specification-use rights.

## Original System.arraycopy and wide-call fixtures

`arraycopy-45_3.jar` contains four original application classes. It covers
int/byte self-overlap and distinct copies, null/type/range failure order,
unchanged destinations, valid empty copies and overflow-sized ranges. The
same sources exercise five-argument static helpers, eight-argument
virtual/interface calls with a long parameter, and an independent callback.
`arraycopy-midlet-45_3.jar` contains a separate original MIDlet combining
arraycopy with notifyPaused; compile-only API declarations are excluded.

ECJ 3.26.0 uses `-1.3 -g:none -warn:-unused -warn:-serial`, producing class
45.3 without CLDC preverification. Independent LF-source compilation reproduced
all five packaged classes. The compiler/packaging recipe, source/class/JAR
hashes and expected values are in [manifest.json](manifest.json) and
`generate_arraycopy.py`. Local producer/restorer processes also continued
before and after copy, after a caught ArrayStoreException, inside a wide-call
frame, and in generic/MIDlet callbacks. These are bounded primitive-array API
checks, not reference-array copying, a complete CLDC library or conformance.


## Original offscreen LCDUI fixtures

Three original application classes exercise the admitted Image/Graphics APIs.
`lcdui-images-45_3.jar` contains the static image scenarios;
`lcdui-callback-45_3.jar` isolates a constructor plus an independent callback
without primitive-array fields or instructions; `lcdui-midlet-45_3.jar` combines
image drawing and a MIDlet notification. The original compile-only Image and
Graphics declarations under `api-lcdui/`, and the earlier MIDlet declarations,
are excluded from all three JARs. No SDK class or image asset is packaged.

ECJ 3.26.0 uses `-1.3 -g:none -warn:-unused -warn:-serial`, producing class
45.3 without CLDC preverification. Independent LF-input compilation reproduced
all three application classes. [manifest.json](manifest.json) records complete
source/class/JAR hashes, compiler and expected results; `generate_lcdui.py`
records fixed stored-entry packaging. Tests observe source-array independence,
ARGB and signed-stride readback, fresh Graphics states sharing one image,
mutability/error/resource limits, state/target restore validation and an image
exceeding 8 MiB with separate maximum array/image payloads. Fresh processes
continued before/after drawing, after a caught native fault, and in generic
and MIDlet callbacks. Canvas/display, PNG/font APIs and full MIDP compatibility
remain unimplemented.

## Original integer and long bitwise fixture

`bitwise-45_3.jar` contains only the original application class
`BitwiseProof.class`. ECJ 3.26.0 on Microsoft OpenJDK 17.0.20 compiles its
source with `-1.3 -g:none -warn:-unused -warn:-serial`; the result is class
45.3 without CLDC preverification. Rebuild using:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/bitwise-classes tests/fixtures/java/BitwiseProof.java
python tests/fixtures/generate_bitwise.py target/bitwise-classes
```

`intCheck()I` and `longCheck()I` return 42 after checking typed bitwise
helpers, XOR complements, masked negative and oversized distances, boundary
shifts and signed versus logical right shifts. `checkpointRoot()I` returns 42
after a helper shifts `1L` by an int distance and XORs it with 15 while its
caller retains `checkpointLong` as a long operand prefix. Completion leaves
`checkpointLong=0x1122334455667788`, `checkpointResult=0x112233445566778f`
and `checkpointState=10`. Source, class and JAR hashes and the full expected
behavior are recorded in [manifest.json](manifest.json). The JAR contains one
`ZIP_STORED` entry with a fixed 1980-01-01 timestamp.

The behavior basis is the JVMS Second Edition Chapter 6 descriptions for
[integer bitwise and shift instructions](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html)
and [long bitwise and shift instructions](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc8.html).
Int distances are masked to five bits and long distances to six; the distance
operand remains int. Signed right shifts extend the sign, logical right
shifts zero-fill, and left shifts discard overflow bits. This fixture is
bounded instruction evidence, not CLDC conformance or certification.

The same source is separately compiled with `-source 1.4 -target 1.4` into
`compiled/BitwiseProof.class` (48.0), because the legacy typed singleton
preparer requires that version and private fields. The 45.3 JAR exercises
the closed bundle. Both compiler outputs have their own hashes; neither is
CLDC-preverified. Checked tests execute both and resume snapshots at each
instruction. A separate producer exits with a live long/int shift stack and
a suspended long caller prefix; a fresh restorer matches the outcome, exact
long statics and last live image before return.

## Original integer arithmetic fixtures

`arithmetic-45_3.jar` contains only `ArithmeticProof.class`;
`arithmetic-callback-45_3.jar` contains only the scalar
`ArithmeticCallbackProof.class`. The source files and deterministic packaging
generator are original GPL-3.0-only project materials. Neither JAR contains
Java API or SDK classes. `compiled/ArithmeticProof.class` is a separate 48.0
build of the same arithmetic source for the legacy typed singleton path; its
state fields are private. None of these class files is CLDC-preverified.

Compile the 45.3 classes and package both JARs with ECJ 3.26.0 on Microsoft
OpenJDK 17.0.20:

```text
python -c "from pathlib import Path; source=Path('tests/fixtures/java'); target=Path('target/arithmetic-input'); target.mkdir(parents=True, exist_ok=True); [(target/name).write_bytes((source/name).read_bytes().replace(b'\r\n', b'\n').replace(b'\r', b'\n')) for name in ('ArithmeticProof.java', 'ArithmeticCallbackProof.java')]"
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/arithmetic-classes target/arithmetic-input/ArithmeticProof.java target/arithmetic-input/ArithmeticCallbackProof.java
python tests/fixtures/generate_arithmetic.py target/arithmetic-classes
```

Compile the typed-only class separately:

```text
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -warn:-unused -warn:-serial -d tests/fixtures/compiled target/arithmetic-input/ArithmeticProof.java
```

`arithmetic()I` returns 42 after exercising signed truncating int and long
division/remainder, zero-divisor `ArithmeticException` handling for all four
forms, minimum-value divided by -1, int negation overflow, long multiplication
overflow, and the low-16-bit `char`/`short` conversions. `caughtRoot()I`
returns 42 after retaining the caught exception in `caughtFault`, writing
`caughtBefore=41`, and completing the post-catch loop with
`caughtAfter=49` and `caughtLoop=3`. `uncaughtRoot()I` leaves
`uncaughtBefore=73` before its division fault escapes. The separate callback
fixture's public no-argument constructor and `tick(int)` can run in an
independent context: after `tick(7)` and `tick(0)`, its private fields are
`tickCount=2`, `quotient=12`, `arithmeticFaults=1`, and
`unexpectedFaults=0`, with `savedFault` retaining the caught exception.
Source/class/JAR hashes and exact behavior are in [manifest.json](manifest.json).

The behavior basis is the JVMS Second Edition Chapter 6 descriptions for
[`ineg`, `idiv`, `irem`, `i2c`, and `i2s`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html)
and [`lmul`, `ldiv`, and `lrem`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc8.html).
The fixtures establish these bounded opcode cases; they do not establish CLDC
conformance, certification, or separate use rights.

## Original arithmetic MIDlet mixed-profile fixture

`arithmetic-midlet-45_3.jar` contains only `ArithmeticMidletProof.class`.
The compile-only `Image`, `Graphics`, `MIDlet`, and
`MIDletStateChangeException` declarations are not packaged. The source and
application class are original GPL-3.0-only project materials; the class is
version 45.3 without CLDC preverification.

Stage the MIDlet source and the four API declarations as UTF-8 LF inputs, then
compile and package the application class with ECJ 3.26.0 on Microsoft
OpenJDK 17.0.20:

```text
python -c "from pathlib import Path; source=Path('tests/fixtures'); target=Path('target/arithmetic-midlet-input'); names=['java/ArithmeticMidletProof.java','api-lcdui/javax/microedition/lcdui/Image.java','api-lcdui/javax/microedition/lcdui/Graphics.java','api-notifications/javax/microedition/midlet/MIDlet.java','api-lifecycle/javax/microedition/midlet/MIDletStateChangeException.java']; [(target/name).parent.mkdir(parents=True,exist_ok=True) for name in names]; [(target/name).write_bytes((source/name).read_bytes().replace(b'\r\n',b'\n').replace(b'\r',b'\n')) for name in names]"
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/arithmetic-midlet-classes target/arithmetic-midlet-input/java/ArithmeticMidletProof.java target/arithmetic-midlet-input/api-lcdui/javax/microedition/lcdui/Image.java target/arithmetic-midlet-input/api-lcdui/javax/microedition/lcdui/Graphics.java target/arithmetic-midlet-input/api-notifications/javax/microedition/midlet/MIDlet.java target/arithmetic-midlet-input/api-lifecycle/javax/microedition/midlet/MIDletStateChangeException.java
python tests/fixtures/generate_arithmetic.py target/arithmetic-midlet-classes arithmetic-midlet-45_3.jar
```

The constructor creates a mutable 2x2 image, its associated `Graphics`, and
two four-element int arrays. `startApp()` catches and saves the fault from
`7 / (marker - marker)`, draws color `0x123456`, reads four ARGB words, copies
three words to the second array at offset one, sets `marker=42`, and calls
`notifyPaused()`. After the start hook the MIDlet is Paused, the image and
Graphics association remain attached, `pixels` is four copies of
`0xff123456`, and `copied` is `[0,0xff123456,0xff123456,0xff123456]`. The
original source, four compile-only API declarations, compiler recipe, and
source/class/JAR hashes are recorded in [manifest.json](manifest.json).

Local producer/restorer processes continued before the arithmetic fault, after
its catch, in an independently spawned scalar callback, and in the mixed
MIDlet hook. The restorer matched the final running core image or complete
session/lifecycle image and the expected guest outcomes. Existing arraycopy
and LCDUI images retained their earlier profiles and continuation results.

## Original callback argument fixtures

`lcdui-callback-arguments-45_3.jar` contains `DrawingCallbackBase.class`,
`DrawingCallbackProof.class`, and the original project-owned
`org/j2mevm/probe/SessionClock.class` declaration. The base's public no-argument constructor
creates a white mutable 3x2 `Image` and its `Graphics`. The derived class
declares only its public constructor, so host callbacks must resolve the
inherited protected methods on the base:

- `sizeChanged(int,int)` saves `width` and `height`, increments `resizeCount`,
  then suspends for 10 virtual nanoseconds through `SessionClock.delayNanos`.
  After resumption it adds the two parameters into `marker`; passing `(37,-9)`
  leaves `width=37`, `height=-9`, `resizeCount=1`, and `marker=28`.
- `paint(Graphics)` saves the argument as `received`, increments `paintCount`,
  sets color `0x123456`, translates by `(1,0)`, and sets clip `(0,0,2,2)`.
  It suspends for 10 virtual nanoseconds, then uses the same argument to fill
  `(0,0,2,2)` and sets `marker=42`.
- The distinct public overload `paint(int)` sets `marker=-7`, allowing exact
  descriptor selection to be distinguished from selection by name alone.
- Public `rejectObject(Object)` sets `marker=-99`; requesting its arbitrary
  reference descriptor as a host callback is intended to fail preparation.

All eight base fields (`image`, `graphics`, `received`, `width`, `height`,
`paintCount`, `resizeCount`, `marker`) are private. On a fresh receiver,
passing its `graphics` to the Graphics overload leaves `received` aliasing
that object and `paintCount=1`. After the timer completes, the image's
row-major pixels are `[0xffffffff,0xff123456,0xff123456,0xffffffff,0xff123456,0xff123456]`
and `marker=42`. Before completion, `marker=0` and the pixels are still white.
The drawing state and Graphics argument are intended to remain live across
the timer suspension and checkpoint/restore.

`pair-callback-45_3.jar` contains `PairCallbackProof.class` and the same
original project-owned `SessionClock.class` declaration. The application has a
public no-argument constructor and protected `sizeChanged(int,int)`. Passing
`(37,-9)` saves private `first=37`, `second=-9`, leaves `total=0` during the
10-nanosecond suspension, then sets `total=28`. Its fields and computation
are integer-only; it has no array or LCDUI references. Both callbacks add the
original parameter locals after the delay, rather than rereading the fields.

These are original GPL-3.0-only application fixtures, not subclasses of
`Canvas` and not evidence of display/screen support. The callback signatures
are drawn from MIDP 2.0
[Canvas.paint](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Canvas.html)
and
[Displayable.sizeChanged](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Displayable.html).
`SessionClock` is a private project probe, not a MIDP timer API. Its original
native declaration is packaged because bundle preparation validates the
declared owner and method before resolving the host service. The existing
original Image/Graphics declarations are compile-only and excluded from the
JARs. The class files are version 45.3
and are not CLDC-preverified. Source/class/JAR hashes and exact commands are
recorded in [manifest.json](manifest.json).

Rebuild offline with ECJ 3.26.0 on Microsoft OpenJDK 17.0.20. Stage source
bytes as UTF-8 with LF line endings, then compile each application separately
and package with Python 3.14.4:

```text
python -c "from pathlib import Path; source=Path('tests/fixtures'); target=Path('target/callback-arguments-input'); names=['java/DrawingCallbackBase.java','java/DrawingCallbackProof.java','java/PairCallbackProof.java','api-lcdui/javax/microedition/lcdui/Image.java','api-lcdui/javax/microedition/lcdui/Graphics.java','java/org/j2mevm/probe/SessionClock.java']; [(target/name).parent.mkdir(parents=True,exist_ok=True) for name in names]; [(target/name).write_bytes((source/name).read_bytes().replace(b'\r\n',b'\n').replace(b'\r',b'\n')) for name in names]"
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/callback-arguments-classes target/callback-arguments-input/java/DrawingCallbackBase.java target/callback-arguments-input/java/DrawingCallbackProof.java target/callback-arguments-input/api-lcdui/javax/microedition/lcdui/Image.java target/callback-arguments-input/api-lcdui/javax/microedition/lcdui/Graphics.java target/callback-arguments-input/java/org/j2mevm/probe/SessionClock.java
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/callback-arguments-classes target/callback-arguments-input/java/PairCallbackProof.java target/callback-arguments-input/java/org/j2mevm/probe/SessionClock.java
python tests/fixtures/generate_callback_arguments.py target/callback-arguments-classes
```

The generator whitelists application classes plus the original project-owned
`SessionClock` declaration and uses `ZIP_STORED`, a fixed 1980-01-01 timestamp,
and `create_system=0`. MIDP API and SDK classes are excluded, and rebuilding
requires no download. These fixtures make no claim
of CLDC/MIDP conformance or resolved specification implementation-use rights.

## Original Canvas/display scene fixture

`canvas-scene-45_3.jar` is original GPL-3.0-only input for the bounded
Canvas/display controller. `canvas_runtime_tests` executes the scene and
separate-process continuations; compilation alone is not runtime evidence.
The JAR contains `CanvasSceneBase.class`, `CanvasScene.class`,
`CanvasSceneMidlet.class`, and the original project-owned native declaration
`org/j2mevm/probe/SessionClock.class`, in that order. All MIDP API and SDK
classes are excluded. `SessionClock` is a private project probe, not a MIDP
timer API; its declaration is required for bundle method resolution.

`CanvasSceneMidlet` has private `display` and `canvas` fields. Its public
no-argument constructor is empty. The first `startApp()` obtains its Display
and constructs one CanvasScene; every start requests that same scene with
`setCurrent`. `pauseApp()` and `destroyApp(boolean)` are empty and do not
issue lifecycle notifications. `CanvasScene` declares only a public
constructor taking Display, so all protected callbacks are inherited from
`CanvasSceneBase`.

The base retains private `display`, `log`, `width`, `height`, `initialWidth`,
`initialHeight`, `paintCount`, `keyValue`, `shownDuringPaint`, `marker`,
`serviceInPaint`, `serviceReturnPaintCount`, `retained`, and `firstGraphics`
fields. Construction reads the initial dimensions before visibility.
Callback log digits identify `sizeChanged=1`,
`showNotify=2`, `paint=3`, `keyPressed=4`, `keyReleased=5`, and `hideNotify=6`.
Each callback appends its digit as `log*10+digit`.

For the configured 3x2 logical screen policy, initial dimensions are `(3,2)`
and the first size/show/paint sequence leaves `log=123`, `width=3`,
`height=2`, `paintCount=1`, and `shownDuringPaint=1`. Paint retains its
Graphics argument, also saving the first argument separately. It fills the
current clip with `0xff123456`, suspends for 10 virtual nanoseconds, then
paints the top-left pixel `0xff345678`; service-specific paints fill their
entire clip with that second color. It sets `marker=42` and translates by
`(1,0)` before returning. During the first delay all six pixels should be
`0xff123456`; afterward the row-major pixels should be
`[0xff345678,0xff123456,0xff123456,0xff123456,0xff123456,0xff123456]`.

Press code 49 requests a 1x1 repaint. Code 50 requests background through
`setCurrent(null)`; the intended host policy retains current and hides the
scene, with a full repaint upon a later foreground grant. Code 51 deliberately
uses `firstGraphics` after its paint has returned. Such use is undefined by
MIDP; this VM reports an explicit unsupported host failure, never
renewed authority when another paint starts. Both press and release save
`keyValue`. These are tested expectations for the bounded controller, including
serial input/hide delivery while paint is suspended and fresh Graphics state
for each paint. They do not establish device or full MIDP conformance.

`CanvasSceneMidlet.startApp` calls `serviceRepaints()` before selecting the
Canvas, exercising the immediate hidden-Canvas return. Key code 52 requests a
1x1 repaint and then services it; its queued release callback runs only after
the servicing paint returns. Code 53 requests a paint whose callback requests
another region and calls `serviceRepaints()` recursively; that nested paint
requests a third region without a nested service. The caller resumes only
after the two nested service paints return, and the third repaint runs later
on the ordinary UI lane. The fixture records `serviceInPaint` and
`serviceReturnPaintCount` for these order assertions. Code 54 calls the method
with no dirty repaint pending and returns without another paint. Requests
made after a service paint starts are left dirty for later unless a nested
service call captures them; this is the bounded controller policy tested by
the fixture.

The original minimal declarations under `api-canvas/` follow MIDP 2.0
[Displayable](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Displayable.html),
[Canvas](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Canvas.html),
and [Display](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Display.html).
Displayable has no public/protected constructor; this compile reference uses
a package-private one. Canvas has a protected constructor, protected abstract
`paint(Graphics)`, empty protected callback bodies, and public final repaint
overloads. Width/height/isShown and Display methods are public; getDisplay
is static. Display has a private compile-reference constructor. Native
modifiers on compile-only service declarations omit bodies; these classes
are not packaged and supply no runtime implementation. Existing MIDlet,
exception, and Graphics declarations are reused unchanged.
This fixture uses the separate original compile-only
`api-canvas-service/javax/microedition/lcdui/Canvas.java` declaration, which
adds the public final `serviceRepaints()` signature; the shared `api-canvas`
declaration remains unchanged for other fixtures.

Rebuild offline using ECJ 3.26.0, Microsoft OpenJDK 17.0.20, and Python
3.14.4. Stage the ten source inputs as UTF-8 with LF line endings:

```text
python -c "from pathlib import Path; source=Path('tests/fixtures'); target=Path('target/canvas-scene-input'); names=['java/CanvasSceneBase.java','java/CanvasScene.java','java/CanvasSceneMidlet.java','api-canvas/javax/microedition/lcdui/Displayable.java','api-canvas-service/javax/microedition/lcdui/Canvas.java','api-canvas/javax/microedition/lcdui/Display.java','api-lcdui/javax/microedition/lcdui/Graphics.java','api-notifications/javax/microedition/midlet/MIDlet.java','api-lifecycle/javax/microedition/midlet/MIDletStateChangeException.java','java/org/j2mevm/probe/SessionClock.java']; [(target/name).parent.mkdir(parents=True,exist_ok=True) for name in names]; [(target/name).write_bytes((source/name).read_bytes().replace(b'\r\n',b'\n').replace(b'\r',b'\n')) for name in names]"
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/canvas-scene-classes target/canvas-scene-input/java/CanvasSceneBase.java target/canvas-scene-input/java/CanvasScene.java target/canvas-scene-input/java/CanvasSceneMidlet.java target/canvas-scene-input/api-canvas/javax/microedition/lcdui/Displayable.java target/canvas-scene-input/api-canvas-service/javax/microedition/lcdui/Canvas.java target/canvas-scene-input/api-canvas/javax/microedition/lcdui/Display.java target/canvas-scene-input/api-lcdui/javax/microedition/lcdui/Graphics.java target/canvas-scene-input/api-notifications/javax/microedition/midlet/MIDlet.java target/canvas-scene-input/api-lifecycle/javax/microedition/midlet/MIDletStateChangeException.java target/canvas-scene-input/java/org/j2mevm/probe/SessionClock.java
python tests/fixtures/generate_canvas_scene.py target/canvas-scene-classes
```

The application and probe classes are 45.3 and not CLDC-preverified.
The generator uses `ZIP_STORED`, fixed 1980-01-01 timestamps and
`create_system=0`. Source/class/JAR hashes and expected behavior are recorded
in [manifest.json](manifest.json). No renderer, SDK runtime, proprietary
fixture, or build-time download is required; specification implementation-use
rights remain a separate unresolved question.

Local VM checks run both argument shapes in fixed and independently spawned
callback contexts, including the inherited protected overloads. Invalid
Graphics arguments preserve the scheduler image and activation identity.
Separate producer/restorer processes continue each suspended shape in both
slot modes, with exact arguments, image pixels, drawing state and final
session images. These are host-directed offscreen callbacks; Canvas/display
event dispatch and screen Graphics lifetime remain separate work.

## Original reference-type bytecode fixtures

`reference-types-45_3.jar` contains the six original public application
classes `ReferenceTypesProof`, `TypeRoot`, `TypeChild`, `TypeBase`,
`TypeDerived`, and `TypeOther`. It contains no Java ME API classes or native
declaration. `reference-types-session-45_3.jar` has the same six application
class files plus the original project-owned
`org/j2mevm/probe/SessionClock.class` declaration. The latter is required when
running `suspendedCastFailure()` or the instance callback `castTick(int)`;
`SessionClock` is a private project probe, not a MIDP timer API. Both JARs
exclude the compile-only Image and Graphics declarations.

The coordinator validated both archives with five Rust integration tests.
Those runs covered the null/class/interface/primitive-array roots, native
Image/Graphics operations, caught/rethrown/distinct CCE identities, and the
uncaught fault at PC 10. The suspended method and castTick(7) also passed
running-frame restore formats 7, 8, and 9 and independent producer/restorer
process checks with matching final session bytes. This is evidence for the
bounded tested runtime path, not CLDC verification, a complete VM, or
MIDP/CLDC conformance.

Expected guest outcomes:

- `nullCast()I` and `nullInstanceof()I` return `0`, preserving a null cast and
  producing the specified false result for `instanceof`.
- `classInstanceof()I` and `interfaceInstanceof()I` return `0` after positive
  subclass, superclass, interface and inherited-superinterface checks, plus
  unrelated-type negatives. `interfaceCastIdentity()I` returns `0` after
  casting one Object alias to both interface levels and preserving identity.
- `subclassCastDispatch()I` returns `0` after an Object-to-TypeBase cast and
  virtual dispatch reaches `TypeDerived.value()I`, which returns `42`.
- `intArrayCastIdentity()I`, `intArrayInstanceof()I`, and
  `primitiveArrayCastFailure()I` return `0`; the last catches the expected
  `ClassCastException` from an `int[]` to `byte[]` cast.
- `caughtFailureRethrow()I` returns `0` when its saved CCE alias survives a
  rethrow and is caught as the same object by a `RuntimeException` handler.
  `distinctCastFailures()I` returns `0` when two separate failed casts produce
  distinct exception identities.
- `suspendedCastFailure()I` returns `0` after a 10-nanosecond
  `SessionClock.delayNanos` call and a later caught CCE. Before the call, the
  frame retains an Object alias and a narrowed TypeBase local; afterward both
  are used. `castTick(I)V` exercises the same retained references in an
  instance callback: on a fresh receiver with argument `7`, it is expected to
  set private static `callbackResult=49` and save the later CCE in
  `savedFailure`.
- `mixedImageGraphicsCasts()I` returns `0` with the host's off-screen MIDP 2.0
  Image/Graphics operations: Object-held handles are cast back to their API
  types, checked with positive and cross-type `instanceof`, then used for
  `getWidth`, `isMutable`, `setColor`, and `fillRect`.
- `uncaughtCastFailure()I` deliberately leaves a CCE uncaught. In the recorded
  class its `checkcast` is at bytecode PC 10, providing a stable fault-PC case.

The source is original GPL-3.0-only project work. ECJ 3.26.0
(`v20210609-0549`, JAR SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) on
Microsoft OpenJDK 17.0.20 compiles UTF-8/LF staged inputs with
`-1.3 -g:none -warn:-unused -warn:-serial`, producing class-file version 45.3
without CLDC preverification. Python 3.14.4 packages the explicit class lists
with `ZIP_STORED`, a fixed 1980-01-01 timestamp, and `create_system=0`.
Independent LF-staged compilation and packaging reproduced both JAR hashes.
Source, class, and JAR hashes, the compiler recipe and tool hash, expected
roots, and specification pointers are recorded in [manifest.json](manifest.json).

Rebuild offline after staging the original sources with LF line endings:

```text
python -c "from pathlib import Path; source=Path('tests/fixtures'); target=Path('target/reference-types-input'); classes=Path('target/reference-types-classes'); names=['java/ReferenceTypesProof.java','java/TypeRoot.java','java/TypeChild.java','java/TypeBase.java','java/TypeDerived.java','java/TypeOther.java','java/org/j2mevm/probe/SessionClock.java','api-lcdui/javax/microedition/lcdui/Image.java','api-lcdui/javax/microedition/lcdui/Graphics.java']; classes.mkdir(parents=True,exist_ok=True); [(target/name).parent.mkdir(parents=True,exist_ok=True) for name in names]; [(target/name).write_bytes((source/name).read_bytes().replace(b'\r\n',b'\n').replace(b'\r',b'\n')) for name in names]"
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/reference-types-classes target/reference-types-input/java/ReferenceTypesProof.java target/reference-types-input/java/TypeRoot.java target/reference-types-input/java/TypeChild.java target/reference-types-input/java/TypeBase.java target/reference-types-input/java/TypeDerived.java target/reference-types-input/java/TypeOther.java target/reference-types-input/api-lcdui/javax/microedition/lcdui/Image.java target/reference-types-input/api-lcdui/javax/microedition/lcdui/Graphics.java target/reference-types-input/java/org/j2mevm/probe/SessionClock.java
python tests/fixtures/generate_reference_types.py target/reference-types-classes
```

The API declarations are compile-time inputs only. Neither API declaration
class is packaged. The JVMS Second Edition Chapter 6
[`checkcast`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc2.html)
and
[`instanceof`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html)
instructions define the opcode cases; the referenced class/interface and
array relations are covered by §§2.8.3, 2.13.2, and 2.15. The
[CLDC 1.1 ClassCastException API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/ClassCastException.html)
places it under `RuntimeException`. The mixed native-operation root uses the
public [MIDP 2.0 Image](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Image.html)
and [Graphics](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html)
contracts. These unpreverified Java 1.3 class files are bounded fixtures, not
CLDC verification, MIDP conformance, or certification evidence, and do not
resolve specification implementation-use rights.

## Original JVM switch fixtures

`compiled/SwitchProof.class` is compiled from the same source as the
`SwitchProof.class` in `switches-45_3.jar`, but uses class-file version 48.0
for the single-class preparation path. The app-only `switches-45_3.jar`
contains only the Java 1.3/version 45.3 class. `switch-callback-45_3.jar` contains
`SwitchCallbackProof.class` and the original project-owned
`org/j2mevm/probe/SessionClock.class` declaration; it contains no Java ME or
vendor classes.

Expected source outcomes:

- `denseRoot()I`, `sparseRoot()I`, `sharedFallthroughRoot()I`, and
  `nestedLoopRoot()I` return `0` when their case and default results match.
- Public `denseValue(I)I` returns 11, 13, 17, 19, and 23 for keys -2 through
  2, respectively, and 29 outside that range. Private `sparseValue(I)I`
  returns 31 for `Integer.MIN_VALUE`, 37 for -10000, 41 for 17, 43 for
  `Integer.MAX_VALUE`, and 47 by default.
- Private `sharedFallthroughValue(I)I` returns 8 for -1 through fallthrough
  into case 0, 5 for 0, 7 for the shared labels 5 and 8, and 11 by default.
  Private `nestedLoopValue(2)` returns 11; nonpositive counts return 0.
- On a fresh `SwitchCallbackProof`, `select(1)` stores `seen=21` before
  suspending for 10 virtual nanoseconds, then its sparse switch uses the
  default weight 5 and stores `result=26`. Both private fields are `int`.

ECJ 3.26.0 (`v20210609-0549`, JAR SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) on
Microsoft OpenJDK 17.0.20 compiles the JAR inputs as UTF-8/LF source using
`-1.3 -g:none -warn:-unused -warn:-serial`, producing version 45.3 without
CLDC preverification. A separate compile of the same `SwitchProof.java` with
`-source 1.4 -target 1.4 -g:none -warn:-unused -warn:-serial` produces the
version 48.0 standalone class, also without preverification. `javap -c -p`
shows `SwitchProof.denseValue(I)I` has a
`tableswitch` at PC 1 and `sparseValue(I)I` a `lookupswitch` at PC 1. In the
callback, `select(I)V` has its dense `tableswitch` at PC 1; the sparse
`lookupswitch` is at PC 80, after `SessionClock.delayNanos` at PC 75. The
shared/fallthrough helper and nested-loop helper provide shared destinations,
default edges, and nested backward branches. The bytecode observations verify
compiler output, not VM support.

Rebuild offline after staging the original sources as UTF-8 with LF endings:

```text
python -c "from pathlib import Path; source=Path('tests/fixtures'); target=Path('target/switch-input'); proof=Path('target/switch-proof-classes'); callback=Path('target/switch-callback-classes'); standalone=Path('target/switch-standalone-classes'); files=['java/SwitchProof.java','java/SwitchCallbackProof.java','java/org/j2mevm/probe/SessionClock.java']; [path.mkdir(parents=True,exist_ok=True) for path in (proof,callback,standalone)]; [(target/name).parent.mkdir(parents=True,exist_ok=True) for name in files]; [(target/name).write_bytes((source/name).read_bytes().replace(b'\r\n',b'\n').replace(b'\r',b'\n')) for name in files]"
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/switch-proof-classes target/switch-input/java/SwitchProof.java
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/switch-callback-classes target/switch-input/java/SwitchCallbackProof.java target/switch-input/java/org/j2mevm/probe/SessionClock.java
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -warn:-unused -warn:-serial -d target/switch-standalone-classes target/switch-input/java/SwitchProof.java
python tests/fixtures/generate_switches.py target/switch-proof-classes target/switch-callback-classes target/switch-standalone-classes
```

The generator copies the separate 48.0 class to `compiled/` and packages the
two 45.3 app/session JARs from their dedicated output directories using
explicit class allowlists, `ZIP_STORED`, a fixed 1980-01-01 timestamp, and
`create_system=0`. Source, class, and JAR hashes, compiler recipes, target
versions, and expected behavior are in [manifest.json](manifest.json).
The opcode clauses are in the JVMS Second Edition Chapter 6
[`tableswitch`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc14.html)
and [`lookupswitch`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc8.html)
entries; §7.10 describes compiling switch statements. These fixtures are
unpreverified class files, not CLDC verification, conformance, or certification
evidence, and do not resolve specification implementation-use rights.

Rust checks execute both preparation paths and restore frames around dense
and sparse switches at each instruction. Corrupted saved PCs inside switch
padding or payload are rejected before target mutation. Separate producer
and restorer processes resume `select(1)` across its timer in fixed and
independent callback contexts, retaining `seen=21`, producing `result=26`
and matching the uninterrupted session image while preserving host pause
and speed controls.

## Original constructor-argument fixtures

`constructor-arguments-45_3.jar` is a closed application bundle containing
only `ConstructorBase`, `ConstructorDerived`, `ConstructorFailure`, and
`ConstructorProof`. `constructor-callback-45_3.jar` contains only
`ConstructorBase`, `ConstructorDerived`, `ConstructorCallbackProof`, and the
original project-owned `org/j2mevm/probe/SessionClock` declaration. That
native declaration is included because the callback invokes it. Neither JAR
contains Java library, Java ME API, or vendor implementation classes.

Expected source outcomes:

- `ConstructorProof.constructorArgumentsRoot()I` returns `42` when the public
  no-argument and integer overloads delegate with `this(...)`, the canonical
  `(IJLjava/lang/Object;[I)V` constructor calls the protected superclass
  `(IJLjava/lang/Object;)V` constructor, and the getters observe the expected
  values. The full call passes `0x1122334455667788L`, an external `Object`
  alias, and an `int[]`; both constructor layers preserve reference identity.
  The superclass sees `value + 1`; the derived fields are assigned after the
  superclass constructor returns. The root returns `0` if any check fails.
- `ConstructorProof.throwableConstructorRoot()I` allocates
  `ConstructorFailure` before entering its `try` range. Its public no-argument
  constructor delegates to `(I)V`, which calls `RuntimeException()V` before
  saving marker `73`. The root throws that same object, catches it as
  `RuntimeException`, and returns `42` only if identity and marker are retained;
  otherwise it returns `0`.
- On a fresh `ConstructorCallbackProof`, `constructAndWait(7)` finishes the
  complete `ConstructorDerived` chain, saves the constructed receiver and its
  external alias, then waits for 10 virtual nanoseconds. After resumption it
  reads the saved object and alias fields; `result()I` is expected to return
  `42`, with `constructed:LConstructorDerived;`,
  `savedAlias:Ljava/lang/Object;`, and `result:I` holding the callback state.

`javap -c -p` places the canonical `ConstructorDerived` direct-super
`invokespecial` at PC 7, its no-argument and integer `this(...)` calls at PCs
26 and 24, respectively, and the `ConstructorFailure` `this(I)V` and
`RuntimeException()V` calls at PCs 3 and 1. In `constructAndWait(I)V`, the
derived-constructor call is at PC 32, the constructed receiver and alias are
stored at PCs 35 and 40, and the clock call is at PC 45. The throwable root
allocates and constructs the failure at PCs 0 and 4, before its protected
range at PCs 10-12.

The original GPL-3.0-only sources are compiled with ECJ 3.26.0
(`v20210609-0549`, compiler JAR SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) on
Microsoft OpenJDK 17.0.20. The class files are version 45.3 and unpreverified.
Python 3.14.4 packages the allowlists with `ZIP_STORED`, a fixed 1980-01-01
timestamp, and `create_system=0`.

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `java/ConstructorBase.java` | 516 | `c7c456b201c0f657740d7eb0396a7d33d0e6de972a9fde7ba9804e9f902dceee` |
| `java/ConstructorDerived.java` | 968 | `da9cf015981ff2e211c40c06fca21c255316a4e22b573ccc78b0000c6fbac094` |
| `java/ConstructorProof.java` | 1715 | `ae9c3074f667d1af20f660ad6f3079fbaaa02d936005b69d8465efa11910525b` |
| `java/ConstructorFailure.java` | 339 | `d0297dd9c6250c9cbd105715f872bcc9281ec6c5f4ad818ff5c4579c413f7856` |
| `java/ConstructorCallbackProof.java` | 1221 | `8584ff1461a2a9114204371afe63d0e3af0e31135eec1f60eeba483a7143a168` |
| `java/org/j2mevm/probe/SessionClock.java` | 156 | `0c249237476eb4818e733d279e571dc9236417c576b4134ec6f1cd9343e8bbdf` |
| `ConstructorBase.class` | 420 | `f018cd225a27137c59cead7d6e7f7a87b373926d2a235565e703045764841049` |
| `ConstructorDerived.class` | 691 | `5e9e90ff94053e425d9ddd6768e2b32892f8ed28bcad008f9d3b7c0b68872ca5` |
| `ConstructorFailure.class` | 266 | `76251d836898c736caa4f8b46b3de270be270e58c1e7e09c5f9f09fc2f6cd839` |
| `ConstructorProof.class` | 879 | `2f8cab539e6aaca53484469badcc78dfcdfe8b7384816b6f94a30388d364f517` |
| `ConstructorCallbackProof.class` | 941 | `b7fc608f82c6dcfb3ae0e5b010cd8785f0c10ce7fe37a1411ab7ae972d33553f` |
| `org/j2mevm/probe/SessionClock.class` | 172 | `04a049a66b2f3cb1385a64b57a96447354ab4e0de757b4a2fa90b4e310f5ecdb` |
| `constructor-arguments-45_3.jar` | 2764 | `1ec8b16f51253f0fcd613b52fce47b93e394478bc332e54d6f03ffcb1787e760` |
| `constructor-callback-45_3.jar` | 2770 | `281c35b9f135a86ed95da357ca720447a38fe4ebffbef484a375ee3cf3b02c2c` |

Rebuild offline after staging source files with LF line endings:

```text
python -c "from pathlib import Path; source=Path('tests/fixtures'); target=Path('target/constructor-argument-input'); names=['java/ConstructorBase.java','java/ConstructorDerived.java','java/ConstructorProof.java','java/ConstructorFailure.java','java/ConstructorCallbackProof.java','java/org/j2mevm/probe/SessionClock.java']; [Path(name).mkdir(parents=True,exist_ok=True) for name in ('target/constructor-static-classes','target/constructor-session-classes')]; [(target/name).parent.mkdir(parents=True,exist_ok=True) for name in names]; [(target/name).write_bytes((source/name).read_bytes().replace(b'\r\n',b'\n').replace(b'\r',b'\n')) for name in names]"
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/constructor-static-classes target/constructor-argument-input/java/ConstructorBase.java target/constructor-argument-input/java/ConstructorDerived.java target/constructor-argument-input/java/ConstructorFailure.java target/constructor-argument-input/java/ConstructorProof.java
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/constructor-session-classes target/constructor-argument-input/java/ConstructorBase.java target/constructor-argument-input/java/ConstructorDerived.java target/constructor-argument-input/java/ConstructorCallbackProof.java target/constructor-argument-input/java/org/j2mevm/probe/SessionClock.java
python tests/fixtures/generate_constructor_arguments.py target/constructor-static-classes target/constructor-session-classes
```

The generator packages explicit class allowlists; the callback archive includes
the `SessionClock` class because `constructAndWait` calls its native method.
The fixture records source expectations and compiler output, not an accepted VM
implementation claim. Relevant JVMS Second Edition references are §3.9
[instance initialization methods](https://docs.oracle.com/javase/specs/jvms/se6/html/Overview.doc.html),
Chapter 6 [`invokespecial`](https://docs.oracle.com/javase/specs/jvms/se6/html/Instructions2.doc6.html),
and §§7.6 and 7.8 for [receiving arguments and working with class instances](https://docs.oracle.com/javase/specs/jvms/se6/html/Compiling.doc.html).
These are bounded, unpreverified Java 1.3-format fixtures, not CLDC
verification, conformance, or certification evidence, and they do not resolve
specification implementation-use rights.

Rust execution checks cover both constructor chains, wide argument/local
ordering, object/array aliases, and a creation trace captured once at the
outermost Throwable constructor. An inner `this(...)` return leaves the
outer allocation incomplete. Completed graphs resume from instruction-level
checkpoints; active constructor frames remain unsupported. Separate producer
and restorer processes continue the finished constructor graph across the
callback timer in fixed and independent contexts, retaining aliases and long
fields and matching the uninterrupted final image under host pause/speed
controls.

## Graphics state getter/setter fixtures

`graphics-state-45_3.jar` contains only the original `GraphicsStateProof`
application class. `graphics-state-canvas-45_3.jar` additionally contains the
original Canvas/MIDlet classes and project-owned `SessionClock` declaration.
The minimal original `api-graphics-state` Graphics declaration is a separate
compile input; earlier `api-lcdui` sources and existing fixture bytes remain
unchanged. No API/SDK classes are included in either archive. Both archives
are unpreverified class-file version 45.3, authored under GPL-3.0-only.

The fixture checks independent solid and dotted state, rejection of an invalid
style, and preservation of the selected style across an active paint restore.
The offscreen outline entry also checks exact clipped line and rounded outline
pixels. The filled areas remain solid while the stroke style is dotted.

The offscreen entry returns `42` after checking packed RGB, component and
gray setters, default state, translated clip queries and clip intersection.
Five invalid color inputs are caught as IllegalArgumentException and preserve
the current color. Null getter/setter/clip calls yield three caught
NullPointerExceptions, including precedence over invalid RGB arguments.
Two Graphics retain independent state on one 4x3 image. Final pixels at
indices 1,2,5,6 are `ff0a141e`, index 11 is `ff4d4d4d`, and the rest are
`ffffffff`. The active `finish()` entry is an instruction checkpoint boundary;
the standalone core's existing completed-run checkpoint restriction remains.

The Canvas entry calls the same original checks, saves result `42`, and
suspends paint for 10 virtual nanoseconds before drawing. At suspension the
screen remains black; after completion only indices 1,2,5,6 are `ff0a141e`.
The press callback deliberately reads the retained Graphics after paint;
release deliberately calls `setGrayScale(300)` through it. Both must fail the
expired context lease before state access, including before argument-range
exception dispatch. That undefined-use failure is project policy, not a MIDP
exception requirement. Separate producer/restorer processes check exact final
screen pixels and complete lifecycle/session image bytes. `unsupportedGray`
is an explicit preparation-rejection probe, not a successful getGrayScale stub.

| Archive | Bytes | SHA-256 |
| --- | ---: | --- |
| `graphics-state-45_3.jar` | 2744 | `dc9e3ba48940bc28b7a95f13ef3d7466e62656c2ce4a83d62acebf6d0949ad3d` |
| `graphics-state-canvas-45_3.jar` | 4568 | `457f39eb11a38d8dd26ea0bcf01f63b4ffec46e37939d3ec5ea918763184576c` |

`manifest.json` records all LF-normalized compiler inputs, class hashes,
expected results and the exact command. The compiler is ECJ 3.26.0
(`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
on Microsoft OpenJDK 17.0.20, using `-1.3 -g:none -warn:-unused -warn:-serial`.
Stage each listed source under `target/graphics-state-input` with LF endings,
run the recorded command, then package with
`python tests/fixtures/generate_graphics_state.py target/graphics-state-classes`.
Python 3.14.4 uses ZIP_STORED, fixed 1980-01-01 timestamps and create_system=0.
The behavior basis is MIDP 2.0
[Graphics](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html)
color, translation, clip and paint-lifetime contracts. This is bounded local
execution evidence, not device qualification, conformance or rights clearance.

## Original heap-collection fixtures

`gc-proof-45_3.jar` contains only the original `GcNode`, `GcProof`, and
`GcImageProof` application classes. `gc-session-45_3.jar` contains only the
original `GcNode`, `GcSessionProof`, and project-owned
`org/j2mevm/probe/SessionClock` declaration. The original compile-only
`api-lcdui` `Image` and `Graphics` declarations are used only to compile
`GcImageProof`; neither declaration is included in a JAR. The session clock
declaration is included because `tick(int)` calls its native delay method.
Both JARs contain original application bytecode only and are unpreverified
class-file version 45.3.

On a fresh application state, `GcProof.makeGarbage()` allocates and discards
512 `GcNode` objects, then returns `42`. `GcProof.retainAll()` links each
successful node into `retainedHead` and increments `retainedCount` only after
construction. With the configured 64-live-node limit, the 65th node allocation
fails while `retainedHead` still reaches 64 nodes and `retainedCount` is 64;
the allocating instruction remains the retry point. `GcProof.arrayGarbage()`
assigns four `int[524288]` arrays in sequence, writes the iteration index at
element zero, and returns `3`. Each array has a 2 MiB element payload; only the
last array remains reachable through `latestArray` after the method returns.

`GcImageProof.createLatest()` creates four 512-by-1024 mutable images in
sequence, retaining only the latest through `latestImage`, then returns
`1536`. The MIDP 2.0 `Image.createImage(int,int)` contract initializes every
pixel to white; GC checks can inspect the retained dimensions and pixel data.

`GcSessionProof` constructs a retained node with value `7`, an alias to that
same node, `int[] { 7, 11 }`, and a two-node cycle reachable only through
`discarded`. Its `retainedWide` field is `0x1122334455667788L`. Calling
`tick(128)` clears the cycle field, creates 128 unretained nodes, changes the
retained node's value to `18`, and waits for 10 virtual nanoseconds. On
resumption, `marker` becomes `42`. At that point `retained` and `alias` still
refer to the same node, the primitive array and long value remain available,
and the discarded cycle is no longer reachable. The timer suspension provides
a process-restore point for session tests.

The 64-node limit, safepoint transition, allocation retry point, and reclamation
timing are project-defined test conditions; these fixtures do not prescribe a
collector algorithm or exact collection schedule. MIDP 2.0 specifies the image
factory's white pixels, while the collector's object-cap behavior is not a Java
ME conformance claim. The fixtures and local compilation do not prove CLDC
verification, device behavior, or Java ME certification, and do not resolve
specification implementation-use rights.

`javap -c -p` reports `GcProof.makeGarbage()` allocation at PC 5 and constructor
call at PC 10. In `retainAll()`, `new GcNode` is at PC 5, the constructor call
at PC 13, and the first `putstatic retainedHead` at PC 16; the post-success
counter increment completes at PC 24. The `newarray int` in `arrayGarbage()`
is at PC 7, followed by `putstatic latestArray` at PC 9. The `Image.createImage`
call in `GcImageProof.createLatest()` is at PC 11, followed by the latest-image
store at PC 14. The session constructor allocates its retained, first cycle,
and second cycle nodes at PCs 5, 50, and 62. `tick(int)` allocates each
unretained node at PC 10 and calls `SessionClock.delayNanos` at PC 48 after
clearing the cycle and updating the retained node.

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `java/GcNode.java` | 222 | `991ae2b0b6b39649c452bbda85d99b2d00b5be8b99cb69924c341ddb6a67fddc` |
| `java/GcProof.java` | 739 | `2d12194e77640c74fca9f4452fc9ee8515e8d1f49f0d8f0c68ac7c81f8763dfc` |
| `java/GcImageProof.java` | 369 | `43e2215f0eeacfda0238f66ca8a41655305344e54c3ddaf7b9b254bc160c8453` |
| `java/GcSessionProof.java` | 932 | `6fb77750a6317f3af07dd80e355fc932edad7d13035b0caec1744ee8ad5742b9` |
| `java/org/j2mevm/probe/SessionClock.java` | 156 | `0c249237476eb4818e733d279e571dc9236417c576b4134ec6f1cd9343e8bbdf` |
| `api-lcdui/javax/microedition/lcdui/Image.java` (compile only) | 618 | `22009827535b20e4ae282ef2d86d5037a3bcf3745b90a1479f5fbfb9e0aa04bb` |
| `api-lcdui/javax/microedition/lcdui/Graphics.java` (compile only) | 431 | `b9ca36e392f9c72fc4894344a312fef4e69c32c3e8b1cf7c997b7b1f04ff3170` |
| `GcNode.class` | 212 | `f947228ac1d382faf4b493a3b562ba5a7bb99389f2063ac1fb3ea964c2f4120e` |
| `GcProof.class` | 506 | `b8ced71b362acc6d7f3fb4dd381910388f0798372ec46e9029c997237d4afd10` |
| `GcImageProof.class` | 422 | `a359bc565f867446b0a3bce9779ce4a174bf20bd3ffafc0b570e7dcdec717916` |
| `GcSessionProof.class` | 713 | `80ea8cd24ec1a7ab26823b14a1380a1562cade7d68dedc9a87d857aacae3ab47` |
| `org/j2mevm/probe/SessionClock.class` | 172 | `04a049a66b2f3cb1385a64b57a96447354ab4e0de757b4a2fa90b4e310f5ecdb` |
| `gc-proof-45_3.jar` | 1476 | `7f37bb18737c0af98e337a922b2e17111b3962a97ddd8d88765256c2b3e80b25` |
| `gc-session-45_3.jar` | 1481 | `ef789912e4a82c0a19b52e7ed0bacc0a8eeac8e7f53337980bc037e5fafb4717` |

The original sources are compiled with ECJ 3.26.0 (`v20210609-0549`, compiler
JAR SHA-256 `ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
on Microsoft OpenJDK 17.0.20 using `-1.3 -g:none -warn:-unused -warn:-serial`.
Python 3.14.4 packages the explicit allowlists with `ZIP_STORED`, a fixed
1980-01-01 timestamp, and `create_system=0`. Rebuild offline after staging the
listed inputs with LF line endings:

```text
python -c "from pathlib import Path; source=Path('tests/fixtures'); target=Path('target/gc-fixture-input'); names=['java/GcNode.java','java/GcProof.java','java/GcImageProof.java','java/GcSessionProof.java','java/org/j2mevm/probe/SessionClock.java','api-lcdui/javax/microedition/lcdui/Image.java','api-lcdui/javax/microedition/lcdui/Graphics.java']; [(target/name).parent.mkdir(parents=True,exist_ok=True) for name in names]; [(target/name).write_bytes((source/name).read_bytes().replace(bytes([13,10]),bytes([10])).replace(bytes([13]),bytes([10]))) for name in names]"
python -c "from pathlib import Path; [Path(name).mkdir(parents=True,exist_ok=True) for name in ('target/gc-proof-classes','target/gc-session-classes')]"
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/gc-proof-classes target/gc-fixture-input/java/GcNode.java target/gc-fixture-input/java/GcProof.java target/gc-fixture-input/java/GcImageProof.java target/gc-fixture-input/api-lcdui/javax/microedition/lcdui/Image.java target/gc-fixture-input/api-lcdui/javax/microedition/lcdui/Graphics.java
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/gc-session-classes target/gc-fixture-input/java/GcNode.java target/gc-fixture-input/java/GcSessionProof.java target/gc-fixture-input/java/org/j2mevm/probe/SessionClock.java
python tests/fixtures/generate_gc_fixtures.py target/gc-proof-classes target/gc-session-classes
```

`manifest.json` records all normalized compiler-input hashes, packaged class
hashes, expected outcomes, and the command. The behavior references are JVMS
Second Edition §3.5.3 (heap allocation and automatic storage management) and
MIDP 2.0 `Image.createImage(int,int)`, `getWidth()`, and `getHeight()`; the
exact 64-object cap and collection checkpoints are project test policy.
The MIDP 2.0 Image API contract states that every pixel in the new mutable
image is white: [Image API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Image.html).

## Graphics line, rectangle, triangle and rounded rectangle fixtures

`graphics-drawing-45_3.jar` contains only the original `GraphicsDrawingProof`.
The Canvas archive adds original `GraphicsDrawingCanvas`,
`GraphicsDrawingMidlet` and project-owned `SessionClock` classes. The separate
original `api-graphics-drawing` declaration supplies compile-time signatures;
no API/SDK classes are packaged.

The application draws a 7x6 image in two phases. The first fills white, then
uses translation (1,1) and a physical clip at (1,1) sized 5x4. It draws the
same line forward/backward, a rectangle with width 3 and height 2, a negative
width no-op, a zero-size rectangle point, and a clipped translated rounded
rectangle with 4x4 corner diameters. The `finish()` helper is an active
offscreen checkpoint boundary. The second phase checks retained state, fills
a six-argument triangle and a point triangle, then draws a diagonal between
both signed-int coordinate extremes. Return value is `42`; the exact
phase/final pixel matrices are literal expectations in
`graphics_drawing_guest_tests`, covering both image and Canvas screen targets.
`roundedNormalization` checks oversized diameters, the backend's square-corner
policy for a negative diameter, and zero/negative width or height no-ops.
Separate `extremeTriangle` creates a 2x2 image and fills all four pixels
`ff123456` using extreme vertices. `nullFailures` catches three
NullPointerExceptions, including before no-op geometry.

The Canvas runs the same application drawing, with a 10-virtual-nanosecond
paint suspension between phases. Result changes from 1 to 42. Emulator pause
preserves the first-phase raster and virtual time. Keys 1/2/3 deliberately
use the expired paint Graphics for line/rectangle/triangle calls; each must
fail the context lease before any drawing, including an otherwise empty
rectangle. This failure is project policy for undefined after-paint use.
Producer/restorer processes compare exact final screen pixels and complete
lifecycle/session bytes. Default solid drawing is the only admitted style.

| Archive | Bytes | SHA-256 |
| --- | ---: | --- |
| `graphics-drawing-45_3.jar` | 1983 | `405fea4e75b42252fc13966aba106321958a73a3b7a764bc76b23128848c5d79` |
| `graphics-drawing-canvas-45_3.jar` | 3831 | `a10d1a039447f06ea694cd5be52cace5e26cf6c4c30c4b1e99569a650da3b5b0` |

The GPL-3.0-only sources and per-class hashes are recorded in `manifest.json`,
with all LF-normalized inputs and the exact compiler command. Compilation uses
ECJ 3.26.0 (`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
on Microsoft OpenJDK 17.0.20 with `-1.3 -g:none -warn:-unused -warn:-serial`.
Stage the listed inputs under `target/graphics-drawing-input` with LF endings,
run that command, then run
`python tests/fixtures/generate_graphics_drawing.py target/graphics-drawing-classes`.
Python 3.14.4 packages explicit allowlists with ZIP_STORED, fixed 1980-01-01
timestamps and create_system=0. Class-file version is 45.3, unpreverified.
The API basis is MIDP 2.0
[Graphics](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html)
drawLine/drawRect/fillTriangle/fillRoundRect and coordinate/clipping
contracts. Diagonal sampling, triangle boundary union, rounded-rectangle
diameter normalization and expired-use failure remain explicit project
policies. These local checks imply no device pixel identity, full MIDP/Nokia
compatibility, certification or implementation-use rights.

## CLDC scalar and char-array fixtures

`cldc-char-array-45_3.jar` contains only the original `CharArrayProof` class.
It has no byte, short, scalar-char or boolean fields/descriptors, so the array
proof can be prepared on its own. `aliasAndCopy()I` checks zero-filled `char[]`
elements, 16-bit unsigned reads, `0xD800`/`0xDFFF` surrogate code units, alias
identity, and an independent `System.arraycopy` copy after a write through the
alias. Its expected return is `295473`. `nullCharLoad()` and
`nullCharStore()` are expected to throw `NullPointerException`;
`negativeCharLoad()` and `upperCharStore()` are expected to throw
`ArrayIndexOutOfBoundsException`. `overlappingCopy()I` exercises same-array
copying in both directions and returns `42` only for the final units
`[1,2,3,3]`. `copyFailuresAreAtomic()I` checks that primitive-kind and range
rejections leave destination `[7,8,9]` unchanged; it returns `42` when the
expected `ArrayStoreException` and `IndexOutOfBoundsException` are caught.
`payloadPressure()I` allocates four 1,048,576-element arrays in sequence,
retains only the latest through two aliases, and returns `1048579` (last
element `3` plus length). Its four 2 MiB allocations are a project GC pressure
probe; collection timing is not specified by the fixture. The char-only
archive has no scalar `B`, `S`, `C`, or `Z` descriptors. `javap` confirms
`newarray`, `caload`, `castore`, and `i2c` in its own class file; this is a
narrow executable fixture, not a CLDC verifier or conformance claim.

`cldc-scalars-45_3.jar` contains only the original `ScalarArrayProof` and
`ScalarArrayCell` classes. It records static and instance `B`, `S`, `C`, and
`Z` fields, `echoByte(B)B`, `echoShort(S)S`, `echoChar(C)C`,
`echoBoolean(Z)Z`, a combined `(BSCZ)I` helper, and a constructor with
descriptor `(BSCZ[C)V`. `staticFields()I` returns `31` with one independent
flag for each scalar field/helper and one for the combined `(BSCZ)I` result;
`falseBooleanField()I` returns `0`. `constructAndCallback()I` returns `255`
with independent flags for the four instance fields, three retained code
units, and combined helper result after the constructed object confirms the
same `char[]` alias. `javap` confirms the helper descriptors and `i2b`, `i2s`,
and `i2c` instructions. The original source uses valid Java narrowing
conversions and only `true`/`false`; it does not assert behavior for malformed
bytecode or noncanonical boolean values.

Both sources are original GPL-3.0-only project work. ECJ 3.26.0
(`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) on
Microsoft OpenJDK 17.0.20 compiles each source separately as class-file
version 45.3 without preverification:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/cldc-char-array-classes target/cldc-scalars-input/java/CharArrayProof.java
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/cldc-scalars-only-classes target/cldc-scalars-input/java/ScalarArrayProof.java
python tests/fixtures/generate_cldc_scalars.py target/cldc-char-array-classes target/cldc-scalars-only-classes
```

Stage the two UTF-8 sources under `target/cldc-scalars-input/java/` with LF
line endings before compiling. Python 3.14.4 packages fixed allowlists using
ZIP_STORED, 1980-01-01 timestamps, and `create_system=0`; no Java API or SDK
class is included. `manifest.json` records source, class, and archive hashes,
compiler details, commands, and expected behavior. The fixture evidence does
not claim CLDC verification, certification, or implementation-use rights.

| Archive | Bytes | SHA-256 |
| --- | ---: | --- |
| `cldc-char-array-45_3.jar` | 1725 | `8f514be592971544ff73e7a13f93b422276bddae2f9610f3fc715e9adc934fe6` |
| `cldc-scalars-45_3.jar` | 2008 | `497e18c4040940d0a688591184f619faa05c6aab96d5c58a611f29ec4d94fd3a` |

## Graphics image, region, copy and RGB blit fixtures

`graphics-blit-45_3.jar` contains only original `GraphicsBlitProof` bytecode.
The Canvas archive adds original `GraphicsBlitCanvas`, `GraphicsBlitMidlet`
and project-owned `SessionClock`. A separate original `api-graphics-blit`
declaration supplies compile-time Graphics signatures; API/SDK classes are
excluded from the explicit packaging allowlists. Earlier fixture inputs and
binaries remain unchanged.

The offscreen application draws image/anchored-region alpha data to a 5x4
blue target, then uses drawRGB with negative and overlapping source strides,
both alpha settings, and an overlapping copyArea. The copied source must be
the raster immediately before the copy. Return is `42`; the exact intermediate,
image-final and screen-final pixels are specified in `graphics_blit_guest_tests`.
Source image/array bytes and drawing state remain unchanged by blits. The
active `finish()` entry is a checkpoint boundary. A second entry records all
eight region transform values in a 72-element array. The failure entry catches
12 errors while an empty clip keeps the target white; null receiver checks
catch four more. Valid empty/nonpositive drawRGB calls do not access array
elements, while null source validation still precedes empty geometry.

`selfImage` deliberately uses the target image as its drawImage source;
MIDP leaves this undefined and the binding returns an explicit unsupported
host failure. drawRegion self-source instead throws IllegalArgumentException,
including for empty geometry. The Rust test also changes the original
`badBoolean` method's false constant to raw integer 2 in memory, verifying the
existing canonical 0/1 native-input restriction without distributing a
malformed fixture. Failed host calls preserve their instruction and pixels.

The Canvas suspends for 10 virtual nanoseconds between image/region and RGB
blits. It then catches IllegalStateException from an empty screen copyArea.
After paint returns, keys 1/2/3/4 attempt image/region/copy/RGB calls through
the expired Graphics; lease rejection must precede null, empty-geometry and
screen-copy checks. Emulator pause preserves the suspended raster. Separate
producer/restorer processes continue to identical final pixels and complete
lifecycle/session bytes, including the caught screen-copy fault trace.

| Archive | Bytes | SHA-256 |
| --- | ---: | --- |
| `graphics-blit-45_3.jar` | 3052 | `2c13984e52bdb0878a8b2f02adefcff720498bd56fec10e49a856bbec189d321` |
| `graphics-blit-canvas-45_3.jar` | 4942 | `e9eefb39720e1f755255585aa49df9847ba0039472513d19aadd00f89847dbe9` |

All sources are GPL-3.0-only and class files are unpreverified version 45.3.
`manifest.json` records LF-normalized source hashes, class hashes, expectations
and the complete command. ECJ 3.26.0 (`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
runs on Microsoft OpenJDK 17.0.20 with
`-1.3 -g:none -warn:-unused -warn:-serial`. Stage the listed inputs under
`target/graphics-blit-input` with LF endings, run the recorded command, then
run `python tests/fixtures/generate_graphics_blit.py target/graphics-blit-classes`.
Python 3.14.4 uses ZIP_STORED, 1980-01-01 timestamps and create_system=0.
The API basis is MIDP 2.0
[Graphics](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html)
drawImage/drawRegion/copyArea/drawRGB. Alpha rounding, multiply-invalid argument
order, nonpositive-region handling and canonical boolean admission are bounded
project policies. Nonopaque mutable-image copying remains explicitly
unsupported; no Nokia transparent-image or broader compatibility is implied.

## MIDP cropped and transformed image factory

`image-region-factory-45_3.jar` contains only the original
`ImageRegionFactoryProof` class. Its compile-only Image and Graphics API
declarations are separate source inputs and are not packaged. The fixture
checks every transform against exact ARGB words in a non-square region,
including transparency; it also checks quarter-turn dimensions, immutable
snapshot behavior after recoloring a mutable source, and null/invalid factory
arguments. Its allocation case fills the image-pixel budget with dead copies,
then verifies that a fresh process can restore the live source and pending
call and produce the expected mirrored ARGB pixels.

Stage the three sources under `target/image-region-factory-input`, normalized
to UTF-8/LF, then compile and package with the existing public fixture toolchain:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/image-region-factory-classes target/image-region-factory-input/java/ImageRegionFactoryProof.java target/image-region-factory-input/api/javax/microedition/lcdui/Image.java target/image-region-factory-input/api/javax/microedition/lcdui/Graphics.java
python tests/fixtures/generate_image_region_factory.py target/image-region-factory-classes
```

ECJ 3.26.0 (`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
runs on Microsoft OpenJDK 17.0.20. The 1,993-byte unpreverified version-45.3
archive has SHA-256
`475504012eabcd3640d7ad6a385e606b476107bad7610f97991890007c71c095`.
`manifest.json` records normalized source and class hashes plus the complete
recipe. The behavior basis is the public MIDP 2.0 Image region factory and
Sprite transform values; this fixture does not establish conformance or
implementation-use rights.

## Original PNG images

`generate_png.py` authors the pixels, sample packing, filters, Adam7 passes and
PNG chunks independently under GPL-3.0-only, using Python's standard-library
`struct` and `zlib` for byte layout, DEFLATE and CRC. No upstream PNG test
images, SDK resources, private game images or third-party sample code are used.
The source basis is MIDP 2.0 Image's PNG subsection and PNG 1.0 / RFC 2083
§§2–7; no specification text is redistributed.

Regenerate from the repository root with:

```sh
python tests/fixtures/generate_png.py
rustfmt --edition 2021 tests/fixtures/png/cases.rs
```

The committed `png/manifest.json` records Python/zlib versions, normalized
source SHA-256, each PNG hash, format/layout and expected straight ARGB pixels
(or a repeated word for large constant images). `png/cases.rs` is the generated
Rust index. The recorded toolchain is Python 3.14.4 and zlib 1.3.1.zlib-ng;
other zlib versions may produce different compressed bytes. CI consumes the
committed PNGs without running the generator or downloading image inputs.

The 29 cases cover all 15 legal PNG color/depth combinations, palette
transparency and omitted opaque palette entries, original-depth gray/RGB tRNS
collisions, 16-bit alpha categories, five filters, Adam7, split IDAT,
stored/fixed/dynamic DEFLATE, and a maximum-pixel RGBA16 row. One case deliberately
contains malformed/CRC-damaged unsupported ancillary metadata, including text,
ICC and APNG controls, to check that ignored content does not change the default
image. `png_image_tests` additionally mutates original chunks for critical/tRNS
CRC and zlib Adler failures, truncation, order and resource-limit rejection.
Expected channel rounding and endpoint-preserving alpha conversion are project
policy documented in the graphics contract. Readback, immutability and drawing
are CPU backend evidence; no guest encoded-image API, device/game compatibility,
MIDP certification or implementation-use clearance is established.

## CLDC String guest fixture

`guest-strings-45_3.jar` contains only the original
`StringGuestProof.class` and `StringLiteralPeer.class`; it bundles no Java
API, CLDC, SDK, or vendor classes. The sources and JAR are
GPL-3.0-only. ECJ 3.26.0 (`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) on
Microsoft OpenJDK 17.0.20 compiles it to class-file version 45.3 without
preverification. Stage the source as UTF-8 with LF endings, then run:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/string-guest-classes target/string-guest-input/java/StringGuestProof.java target/string-guest-input/java/StringLiteralPeer.java
python tests/fixtures/generate_string_guest.py target/string-guest-classes
```

The generator writes a stored JAR with two explicit class allowlist entries,
fixed 1980-01-01 timestamp, and `create_system=0`. It checks the class-file
version and parses both classes' literal-return methods. It requires
`wideLiteral()Ljava/lang/String;` to contain an actual
`ldc_w` of `WIDE_MARKER` through a constant-pool index greater than 255.
The recorded `ldc_w` index is 736. It also checks the peer's distinct constant
pool entry for `WIDE_MARKER` and the class-file modified UTF-8 bytes for NUL,
U+D800, and U+DC00 in a string literal. No compiler or API class is
redistributed. It also checks that `arrayThroughObject()I` reaches a
`char[]` only through the `String.toCharArray()[C` method reference: the
entry has no array load/store, allocation, or cast opcode, and guest field
and method descriptors expose no `[C`; the result is stored only as Object.

`constructorsAndUnits()I`, `valueMethods()I`,
`nullAndRangeFailuresAreAtomic()I`, `checkpointRoot()I`, `payloadPressure()I`,
and `wideLdc()I` return 42 when their checks pass. The constructors cover
`()V`, `(Ljava/lang/String;)V`, `([C)V`, and `([CII)V`; method references
exercise `length`, `charAt`, `equals`, `compareTo`, `hashCode`, `getChars`,
both `substring` overloads, `concat`, `trim`, `intern`, `toString`,
`toCharArray`, both `startsWith` overloads, and `endsWith`. The UTF-16 checks
include NUL and separated surrogate code units. Invalid source and destination
ranges catch `IndexOutOfBoundsException`, and failed `getChars` copies must
leave the destination unchanged. `arrayThroughObject()I` returns 42 after
keeping the converted array in an Object field and checking reference identity
and its length without guest char-array metadata or array access bytecodes.

`checkpointRoot()I` explicitly interns a char-array-built value before its
`"LATE"` literal is executed. It stores canonical, alias, and copied strings
in private static fields, calls the integer-only `checkpointGate()I`, then
loads the literal. The public no-argument launch constructor calls the peer's
`launchValue()Ljava/lang/String;` to set its private `constructorLiteral`
field to `"BOOT"`. The public instance `root()I` entry returns the
checkpoint-root result.

The public no-argument callbacks `checkpointCallback()V`,
`pressureCallback()V`, and `literalCallback()V` store their integer results
in private `callbackResult:I`. The literal-only callback reaches
`wideLdc()I`, the two literal-return methods, and the launch literal without
reaching any char-array code.

`payloadPressure()I` retains a small interned value in a static field, then
offers a gate where a Rust test can capture its identity. It clears the guest
field and locals so the intern pool is the only guest root. A helper constructs
and drops a temporary 300,000-unit String; a second helper constructs another
300,000-unit String and stores it in private static `pressureSecond` and
`pressureAlias` fields. The second construction crosses the 1 MiB aggregate
UTF-16 payload threshold and should collect the first temporary String. A
second `checkpointGate()I` occurs only after the constructor completes. After
that gate, the `"KEEP"` literal and a duplicate char-array String are
interned, and private `pressureInternAlias` retains the canonical result.
Rust can compare its ID with the one captured at the first gate to verify the
intern-table root survived collection. The entry returns 42 if the second
String is intact and the literal resolves to that retained canonical object.
Collection timing is project heap policy, not a Java-specified schedule.

`wideLdc()I` executes repeated loads of `WIDE_MARKER` in each class and
requires the canonical object identity to match across their constant pools.

`manifest.json` records normalized source/compiler-input bytes, compiler and
class hashes, the JAR hash, expected results, and the specification basis:
the Oracle-hosted CLDC 1.1 `java.lang.String` API and JVMS Second Edition
class-file/constant-loading contracts. These unpreverified fixtures are not a
CLDC verifier, conformance, certification, or implementation-use-rights claim.

## String ConstantValue initialization fixture

`StringConstantValueProducer.class` and `StringConstantValueReader.class` are
original, unpreverified 48.0 guest classes. The producer declares a mutable
static `String VALUE` and checks it from `<clinit>`; the consumer is compiled
against that non-final declaration so its `getstatic` is retained. After
compilation, `add_string_constant_value.py` adds one valid String
`ConstantValue` attribute to the producer without changing its bytecode. No
Java API, SDK, CLDC, or vendor class is packaged.

Stage the two Java sources as UTF-8 with LF line endings, compile with ECJ
3.26.0 (`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) on
Microsoft OpenJDK 17.0.20, then add the attribute and copy the consumer:

```text
python -c "from pathlib import Path; source=Path('tests/fixtures/java'); target=Path('target/string-constant-value-input'); target.mkdir(parents=True, exist_ok=True); names=['StringConstantValueProducer.java','StringConstantValueReader.java']; [(target/name).write_bytes((source/name).read_bytes().replace(b'\\r\\n',b'\\n').replace(b'\\r',b'\\n')) for name in names]"
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -warn:-unused -warn:-serial -d target/string-constant-value-classes target/string-constant-value-input/StringConstantValueProducer.java target/string-constant-value-input/StringConstantValueReader.java
python tests/fixtures/add_string_constant_value.py target/string-constant-value-classes/StringConstantValueProducer.class tests/fixtures/compiled/StringConstantValueProducer.class
copy target/string-constant-value-classes/StringConstantValueReader.class tests/fixtures/compiled/StringConstantValueReader.class
```

`answer()I` returns 42 after checking that the field is non-null, is the same
object as the reader's literal, and remains that literal after `intern()`;
the producer's initializer also records that it observed the assigned value
before `<clinit>` ran. A checkpoint is taken after producer initialization
while the reader is still at its first `getstatic`. One process exits after
writing it, and a separate process restores it and reaches the same result.
The manifest records source and class hashes. Behavior follows JVMS Second
Edition §§4.7.2, 5.1, and 5.5; this is a bounded VM experiment, not a
conformance claim.

## CLDC String search and conversion

`string-index-of-45_3.jar` contains only the original
`StringIndexOfProof.class`; no Java API or library classes are packaged. It
checks first and overlapping matches, no-match and empty-needle behavior,
negative starts, `fromIndex == length`, `fromIndex > length` including the
empty needle, null-argument exceptions before the out-of-range shortcut, and
matches spanning UTF-16 surrogate units. The Object conversion probe checks
null input, the returned String identity, and a guest override returning null
or throwing. A fresh process resumes the first override after it updates a
guest field.

Stage the UTF-8 source under `target/string-index-of-input` with LF endings,
then compile and package it using the existing fixture toolchain:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/string-index-of-classes target/string-index-of-input/java/StringIndexOfProof.java
copy target/string-index-of-classes/StringIndexOfProof.class tests/fixtures/compiled/
python tests/fixtures/generate_string_index_of.py target/string-index-of-classes
```

ECJ 3.26.0 (`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
runs on Microsoft OpenJDK 17.0.20. The 2,932-byte unpreverified version-45.3
JAR SHA-256 is
`2e6c0ee3723f385b19777f9898b1ea24a21c57116b67661171d5f8b427ad359f`.
The behavior basis is the Oracle CLDC 1.1 public
[String API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/String.html)
`indexOf`, `startsWith` and `valueOf` contracts. The guest choice for an empty needle above the string
length follows the explicit minimum-start predicate instead of the page's
clamping prose; it does not resolve historical device behavior or establish
CLDC conformance or implementation-use rights.


## String method-table boundary

`string-method-limit-45_3.jar` contains only the original GPL-3.0-only
`StringMethodLimitProof` class. Its public constructor, `root()I` and
`part0()I` through `part61()I` are exactly 64 declared and reachable guest
methods. The root constructs its own class and uses all four supported String
constructors before following the helper chain to 42. The prepared program
therefore has 74 methods: 64 guest, six bootstrap and four generated String
wrappers. This is a project resource-policy boundary, not a Java method limit.
The guest String regression checkpoints/restores both the core and a two-root
scheduler (root plus part61), then verifies the result 42 in both contexts.

Stage the original Java source as LF-normalized UTF-8 in the corresponding
`target/string-method-limit-input/java` path. Compile with the same ECJ 3.26.0
and Microsoft OpenJDK 17.0.20 used above, then package deterministically:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/string-method-limit-classes target/string-method-limit-input/java/StringMethodLimitProof.java
python tests/fixtures/generate_string_method_limit.py target/string-method-limit-classes
```

The one-class stored JAR uses a fixed timestamp and explicit allowlist;
`manifest.json` records source, exact compiler-input, class and JAR hashes,
45.3 version, rights and expected results. No bootstrap/API classes or compiler
are packaged. CLDC preverification and conformance are not established.

## Original PNG byte-array guest fixture

`png-guest-45_3.jar` contains only `PngImageProof`, `PngCallbackProof` and
`PngFixtureData`, authored for this project under GPL-3.0-only. The original
compile-only Image/Graphics declarations in `api-png/` are excluded from the
JAR. No SDK, game, external image or third-party VM implementation is packaged.
`PngFixtureData` embeds the existing original alpha16 PNG and independently
packed pressure/oversized headers from `generate_png_guest.py`.

Regenerate data with `python tests/fixtures/generate_png_guest.py --sources`.
Stage the three Java sources and two `api-png/` declarations into the equivalent
`target/png-guest-input/` paths, normalizing source bytes to LF, then compile:

```sh
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/png-guest-classes target/png-guest-input/java/PngImageProof.java target/png-guest-input/java/PngCallbackProof.java target/png-guest-input/java/PngFixtureData.java target/png-guest-input/api-png/javax/microedition/lcdui/Image.java target/png-guest-input/api-png/javax/microedition/lcdui/Graphics.java
python tests/fixtures/generate_png_guest.py target/png-guest-classes
```

ECJ 3.26.0 (`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
ran on Microsoft OpenJDK 17.0.20, producing unpreverified 45.3 classes.
Data generation used Python 3.14.4 / zlib 1.3.1.zlib-ng. The manifest records
LF-input/class/JAR hashes, expected values, command, allowlist and source basis.
The compile-only public names/signatures follow the MIDP Image contract; the
inclusive-end range policy and the conflicting MIDP 2.0 formula are qualified
in the [graphics contract](../../docs/graphics-lcdui-contract.md#encoded-byte-array-factory).

The guest tests cover exact whole/end/padded ranges, input independence,
null/range/CRC/trailing-data faults, alpha16 readback, immutable graphics refusal
and source-over drawing. Pixel-pressure collection retains the current source
without advancing the failed instruction, scheduler quantum or virtual time.
Host pixel-limit failures do not commit an Image. Core checkpoints before/after
native decode and after caught faults, plus callback checkpoints before/after
loading, continue in different processes using existing array/image records.
These are bounded guest API and recovery observations, not game/device
qualification, Java certification, full LCDUI, or resolved implementation-use
rights. Public CI consumes the original committed JAR without ECJ or SDK access.

## MIDP named image resource fixture

`named-image.jar` contains only the original `NamedImageProof` class and two
package resources. The valid `imageprobe/pixels.png` is the existing original
`png/rgb8-opaque.png`; `imageprobe/malformed.png` flips its final CRC byte. The
compile-only Image declaration is not packaged. The guest checks a relative
name with dot-segment normalization, an absolute JAR-root name, dimensions,
immutability and exact pixels. It also requires `IOException` for a missing or
malformed resource and `NullPointerException` for a null name. The integration
test first drops a 1024x1024 mutable Image so named-image allocation must
collect its 4 MiB pixel payload. It then checkpoints and restores the decoded
Image using the existing heap image record.

Normalize and stage the Java source and compile-only declaration under
`target/named-image-input/`, then compile and package:

```sh
python -c "from pathlib import Path; source=Path('tests/fixtures'); target=Path('target/named-image-input'); names=['java/NamedImageProof.java','api-named-image/javax/microedition/lcdui/Image.java']; [(target/name).parent.mkdir(parents=True,exist_ok=True) for name in names]; [(target/name).write_bytes((source/name).read_bytes().replace(bytes([13,10]),bytes([10])).replace(bytes([13]),bytes([10]))) for name in names]"
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/named-image-classes target/named-image-input/java/NamedImageProof.java target/named-image-input/api-named-image/javax/microedition/lcdui/Image.java
python tests/fixtures/generate_named_image.py target/named-image-classes
```

ECJ 3.26.0 (`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
on Microsoft OpenJDK 17.0.20 produces an unpreverified 45.3 class. Python
3.14.4 packages a fixed-order, `ZIP_STORED` archive with 1980-01-01 timestamps
and `create_system=0`. `manifest.json` records normalized Java, API-stub and
generator hashes, the original PNG and corrupted resource hashes, class/JAR
hashes and expected results. No API classes or compiler binary are packaged.
The behavior basis is MIDP 2.0 `Image.createImage(String)` and Application
Resource Files. Since the static factory does not specify the class anchor for
relative names, this project resolves them from the guest class containing the
call. This fixture is not conformance or specification implementation-use
evidence.

## Original MIDlet feature-composition fixture

`midlet-composition-45_3.jar` contains only the original GPL-3.0-only
`CompositionMidlet` and `CompositionCanvas` classes. It combines the admitted
String and Image APIs with the Canvas lifecycle instead of testing their heap
profiles separately. The Canvas interns a char-array String before its equal
literal is loaded, decodes the original `png/rgb8-opaque.png` bytes, and paints
three opaque pixels over a solid background. Key 3 changes the background and
requests a repaint. No font, resource-stream or guest Thread API is used.

Stage the manifest's nine Java inputs into their equivalent
`target/composition-input/` paths, normalizing to LF, then run:

```sh
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/composition-classes target/composition-input/java/CompositionMidlet.java target/composition-input/java/CompositionCanvas.java target/composition-input/api-canvas-service/javax/microedition/lcdui/Canvas.java target/composition-input/api-canvas/javax/microedition/lcdui/Display.java target/composition-input/api-canvas/javax/microedition/lcdui/Displayable.java target/composition-input/api-graphics-blit/javax/microedition/lcdui/Graphics.java target/composition-input/api-notifications/javax/microedition/midlet/MIDlet.java target/composition-input/api-lifecycle/javax/microedition/midlet/MIDletStateChangeException.java target/composition-input/api-png/javax/microedition/lcdui/Image.java
python tests/fixtures/generate_midlet_composition.py target/composition-classes
```

ECJ 3.26.0 (`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
on Microsoft OpenJDK 17.0.20 produces unpreverified 45.3 classes. The packaging
script checks the two-class allowlist/version and fixes ZIP timestamps. API
classes and compiler binaries are excluded. The manifest records normalized
source/compiler-input, class, JAR and original PNG hashes and expected results.

The composition test harness wraps the unchanged original class entries in a
package with an original manifest and generates a matching UTF-8 JAD. The JAD
selects the MIDP-2.1 declaration and MIDP.CLDC environment and overrides the
second entry's class. Both the producer and the fresh-process
restorer select that ordinal through `MidletRuntime::new_from_package`.

The host captures phase 1 before the factory and phase 2 after Image storage,
with paint still active and a key queued for virtual time 7. Pause preserves
all checkpoint bytes; a 250% host rate scales elapsed times 3 then 1 to virtual
times 7 then 10. Each sequential producer/restorer pair finishes with phase 45,
key sum 3 and pixels `[ff000000,ff123456,ffffffff,ff102033,ff102033,ff102033]`.
The complete lifecycle/session images must also match. Host pause/rate are
set on the target before restore; they are host policy, not durable guest state.

The basis is the existing CLDC 1.1 String and MIDP 2.0 lifecycle/graphics
contracts, including the documented PNG range policy. This is bounded local
composition and different-process recovery evidence, not full MIDP, CLDC
preverification, game compatibility or resolution of the publication gate.

## CLDC byte-array output stream fixture

`byte-array-output-45_3.jar` contains only the original application classes
`ByteArrayOutputProof`, `ExposedByteArrayOutput`, `CountingOutput`, and
`BulkCountingOutput`. The compile-only `java.io` declarations under
`api-baos/` are not packaged. ECJ 3.26.0 (`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) on
Microsoft OpenJDK 17.0.20 compiles LF-normalized sources to unpreverified
class-file version 45.3:

```sh
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/byte-array-output-classes target/byte-array-output-input/java/ByteArrayOutputProof.java target/byte-array-output-input/java/ExposedByteArrayOutput.java target/byte-array-output-input/java/CountingOutput.java target/byte-array-output-input/java/BulkCountingOutput.java target/byte-array-output-input/api-baos/java/io/OutputStream.java target/byte-array-output-input/api-baos/java/io/ByteArrayOutputStream.java target/byte-array-output-input/api-baos/java/io/IOException.java
python tests/fixtures/generate_byte_array_output.py target/byte-array-output-classes
```

The generator validates each class name and version and packages a four-class
allowlist with stored entries, fixed timestamps, and `create_system=0`. The
manifest records normalized source/compiler-input, class, generator, and JAR
hashes, the original API basis, expected results, and compiler recipe. The API
stubs exist only to compile the original guest sources; no SDK, Java API
classes, or compiler is redistributed.

The static proof entries cover byte masking, copy and buffer identity, growth,
reset, overlapping self-buffer ranges, protected `buf`/`count` observation,
raw negative-count state, constructor and write argument faults, and dynamic
dispatch through `OutputStream`. The default bulk loop observes a source-byte
mutation made by the first virtual `write(int)` call; a separate proof catches
a guest `RuntimeException` after two successful bytes and checks those partial
effects. `fieldsBetweenUpdates()I` suspends after replacing `buf` but before
replacing `count`, so the checkpoint contains a count larger than the new
buffer. `rawCountAndReset()I` suspends with a null buffer and negative count,
then verifies raw `size()` and `reset()`.

`pressureAndRetainedAliases()I` retains the live output object, its old backing
array, and an independent `toByteArray()` copy in actual static fields before
allocating 80 short-lived arrays. `checkpointGate()I` is reached after object
pressure has collected dead arrays; the live protected buffer and aliases must
remain observable. Public no-argument callbacks store proof results in the
private `callbackResult:I` field, and the public no-argument main constructor
sets `launchMarker:I` for session launch and different-process restore checks.
These fixtures exercise the bounded CLDC 1.1 API surface and project checkpoint
policy; they do not establish full CLDC verification, conformance, or
specification implementation-use rights.

## CLDC Reader fixture

The [Reader proof](java/ReaderProof.java) exercises inherited character reads
and `skip(long)` through a guest subclass. It checks lock identity, UTF-16
values including `0xffff` and an unpaired surrogate, zero and negative skip,
long counts, EOF, I/O faults, over-read and null-lock cases, and
constructor-time skip. The Rust integration test restores checkpoints
in fresh processes while either the inherited read or skip call is pending in
the subclass override.

Normalize the UTF-8 sources to LF at the paths below. Use ECJ 3.26.0 with
Microsoft OpenJDK 17.0.20. Keep the original compiler-only Reader and
IOException classes out of the JAR.

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/reader-classes target/reader-input/tests/fixtures/java/ReaderProof.java target/reader-input/tests/fixtures/api-reader/java/io/Reader.java target/reader-input/tests/fixtures/api-baos/java/io/IOException.java
python tests/fixtures/generate_reader.py target/reader-classes
```

`reader-45_3.jar` contains only `ReaderProof` and `FixtureReader` at version
45.3 without preverification. Its SHA-256 is
`6bb731d9521261d0cd495544a4dc4428271fba17694cda2a0f608969b15d7a89`. See [the manifest](manifest.json)
for source and class digests.

## CLDC Writer fixture

The [Writer proof](java/WriterProof.java) verifies both lock constructors,
`write(int)` truncation to the low 16 bits, char-array and String convenience
delegation, UTF-16 units (including NUL, an unpaired surrogate, and `0xffff`),
guest null/range failures, and identity-preserving `IOException` propagation
from subclass `write`, `flush`, and `close`. Its ranged-write override uses
`synchronized(lock)`. The Rust integration test restores in a new process with
the generated String-range method and locked guest override on the stack.

Compile against the original compile-only Writer and IOException declarations;
the API declarations are not packaged. Use ECJ 3.26.0 with Microsoft OpenJDK
17.0.20; the compiler is not redistributed.

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/writer-classes tests/fixtures/java/WriterProof.java tests/fixtures/api-writer/java/io/Writer.java tests/fixtures/api-baos/java/io/IOException.java
python tests/fixtures/generate_writer.py target/writer-classes
```

`writer-45_3.jar` contains only `WriterProof` and `FixtureWriter` at version
45.3 without preverification. Its SHA-256 is
`c314137734c29a93eca974ef976474d64dafc5e8aa7c2e2d33de0cfcf0d881ff`. The
[manifest](manifest.json) records source/class/archive hashes and the Oracle
CLDC 1.1 Writer API contract. This original behavior probe is not a
conformance test.

## Synchronized instance method fixture

The [synchronized-method proof](java/SynchronizedMethodProof.java) exercises
virtual selection of a synchronized override, a private synchronized call,
reentry shared with an explicit `synchronized(this)` block, exception handling
inside the held method, and a contended interface call. The scheduler test
checks that the blocked caller retains its invocation PC and receiver operand,
then restores the owner and blocked caller in a new process. The owner exits
abruptly from the synchronized method; the contender must acquire the released
monitor and both roots must return their expected values.

Compile the original source with ECJ 3.26.0 and Microsoft OpenJDK 17.0.20:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/synchronized-method-classes tests/fixtures/java/SynchronizedMethodProof.java
python tests/fixtures/generate_synchronized_methods.py target/synchronized-method-classes
```

`synchronized-methods-45_3.jar` contains only the proof, interface, base and
implementation classes at version 45.3 without preverification. Its SHA-256 is
`81588fba90e8300170cdffee7c1611f1ac91bbec10473eb402b9a51bfa03913a`. The
[manifest](manifest.json) records normalized source, class and archive hashes.
The fixture is an original behavior probe, not a conformance test.

## CLDC InputStreamReader fixture

The [InputStreamReader proof](java/InputStreamReaderProof.java) checks the
one-argument constructor with null and a virtual guest `InputStream`. It
verifies ISO-8859-1 mapping for bytes `00`, `80`, and `ff`, ranged and single
character reads, zero length, invalid and null ranges, `ready()`, EOF,
idempotent close, reads after close, and partial `IOException` behavior. The
Rust integration test also restores a checkpoint in a new process while the
guest stream's `read()` is pending. The fixture observes Kilox's ISO-8859-1
default policy; it is not a CLDC conformance test.

Compile against the original compile-only API declarations and keep those API
classes out of the archive. Use ECJ 3.26.0 with Microsoft OpenJDK 17.0.20; the
compiler is not redistributed.

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/input-stream-reader-classes tests/fixtures/java/InputStreamReaderProof.java tests/fixtures/api-input-stream-reader/java/io/InputStream.java tests/fixtures/api-input-stream-reader/java/io/InputStreamReader.java tests/fixtures/api-reader/java/io/Reader.java tests/fixtures/api-baos/java/io/IOException.java
python tests/fixtures/generate_input_stream_reader.py target/input-stream-reader-classes
```

The packager writes the two original application classes as version 45.3 with
fixed ZIP timestamps and no preverification. The [fixture manifest](manifest.json)
records the source, class, and archive hashes plus the Oracle CLDC 1.1 API
references used to check the public signatures and behavior.

## MIDP LCDUI command callback fixture

`lcdui-command-callback-45_3.jar` contains two original guest classes:
`CommandCallbackMidlet` and `CommandCallbackCanvas`. The separate
`api-command/javax/microedition/lcdui` declarations and the existing lifecycle
declarations are original compile-only signatures; none are packaged in the
JAR. The MIDlet creates a primary command (`Primary`, `Run Primary`, `OK=4`,
priority 1) with the four-argument constructor and a secondary command
(`Secondary`, `BACK=2`, priority 2) with the short-label constructor. It adds
both commands to its Canvas, removes the secondary, installs itself as the
Canvas's `CommandListener`, and makes that Canvas current. The public callback
fields record callback count, command identity, command metadata, Displayable
identity, and the number of deliveries whose command and Displayable both
match. A first matching callback leaves the primary registered; a second
matching callback removes it.

The recipe uses ECJ 3.26.0 (compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) with
Microsoft OpenJDK 17.0.20, targeting class-file version 45.3 without debug
attributes. The compiler binary is not redistributed. Rebuild from the
repository root with a permitted local copy of ECJ:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/command-callback-classes tests/fixtures/api-command/javax/microedition/lcdui/Command.java tests/fixtures/api-command/javax/microedition/lcdui/CommandListener.java tests/fixtures/api-command/javax/microedition/lcdui/Displayable.java tests/fixtures/api-command/javax/microedition/lcdui/Canvas.java tests/fixtures/api-command/javax/microedition/lcdui/Display.java tests/fixtures/api-command/javax/microedition/lcdui/Graphics.java tests/fixtures/api-lifecycle/javax/microedition/midlet/MIDlet.java tests/fixtures/api-lifecycle/javax/microedition/midlet/MIDletStateChangeException.java tests/fixtures/java/CommandCallbackMidlet.java tests/fixtures/java/CommandCallbackCanvas.java
python tests/fixtures/generate_lcdui_command_callback.py target/command-callback-classes
```

The deterministic Python 3.14.4 packager uses stored ZIP entries, fixed
1980-01-01 timestamps, and an explicit two-class allowlist. The resulting
2,433-byte JAR SHA-256 is
`399c6d5d03c29e970523c460865baf893616544e2e63a3f4bf70a3cd1f6050be`. Its API
descriptors follow the MIDP 1.0 `Command`, `Displayable`, and `CommandListener`
contracts, plus the MIDP 2.0 long-label constructor and getter
([Command](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Command.html),
[Displayable](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Displayable.html),
[CommandListener](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/CommandListener.html)). These are API references, not implementation source or a determination of implementation-use rights. The fixture is not a conformance claim.

## MIDP LCDUI GameCanvas fixture

`lcdui-game-canvas-45_3.jar` contains the original MIDlet and GameCanvas source
classes. Source hashes are UTF-8 with LF normalization; class and archive hashes
cover the exact compiled and packaged bytes.

| Kind | Path | SHA-256 |
| --- | --- | --- |
| Source | `java/GameCanvasMidlet.java` | `ba764b0af3d92c774f993ebd9e1cf8502c6772093b184ae3b40a174fe4d9c8e0` |
| Source | `java/GameCanvasProof.java` | `8156eb5bc119fb4e2ffd637d84d0dc9c2e3bcbf0b41880f502872717b14b9572` |
| Class | `GameCanvasMidlet.class` | `002110ce33322c7b880b34a4d665cd1ffdce8b51ae871f4711f107e1d5e6c823` |
| Class | `GameCanvasProof.class` | `94d3e8c02b7b12d0a0ae38bdd00f6cc756e586a6857f7786ad66e7688626dfa4` |
| JAR | `lcdui-game-canvas-45_3.jar` (2,023 bytes) | `6ec02a2c59051b2e058a134be228c9de50647b90c20802533990bb302e834770` |

After the clipped flush, ordinary key code 42 (`*`) calls `flushGraphics()` to
show the full buffer without requesting repaint. Ordinary key code 35 (`#`)
requests repaint separately. Each key callback calls the inherited
Canvas default before changing the fixture state.

## MIDP Layer and Sprite fixture

`sprite-layer-45_3.jar` contains only the original `SpriteLayerProof` class.
The local `api-sprite/` and `api-lcdui/` declarations are original,
compile-only public API signatures and are excluded from the archive. Source
hashes are UTF-8 with LF normalization; class and archive hashes cover the
exact compiled and packaged bytes.

| Kind | Path | SHA-256 |
| --- | --- | --- |
| Source | `java/SpriteLayerProof.java` | `919b15043e4479cf3738260fec3ec11349d2cde95a662767a576c899e24f06ba` |
| Compile-only API | `api-sprite/javax/microedition/lcdui/game/Layer.java` | `f8e07128e9646c20374c1b7ff3eb92c00726fc64c8854518598912e945f29692` |
| Compile-only API | `api-sprite/javax/microedition/lcdui/game/Sprite.java` | `f38dc40a587ace2fc5515262a80e2c8701481b891ead3dc103dd253b8f272ad4` |
| Compile-only API | `api-lcdui/javax/microedition/lcdui/Graphics.java` | `b9ca36e392f9c72fc4894344a312fef4e69c32c3e8b1cf7c997b7b1f04ff3170` |
| Compile-only API | `api-lcdui/javax/microedition/lcdui/Image.java` | `22009827535b20e4ae282ef2d86d5037a3bcf3745b90a1479f5fbfb9e0aa04bb` |
| Packager | `generate_sprite_layer.py` | `4fcd3fab6683306e2ca884b9dfb5a7e68e085ce4201bfc9627ea07e21c1373fb` |
| Class | `SpriteLayerProof.class` | `0f3fa78bdd3092977f2a908ba5e5861ad45af0b18bc760f8b79d6c833cf9b814` |
| JAR | `sprite-layer-45_3.jar` (2,188 bytes) | `05504b52c195800071d2d2fc37fc246e31d4beda9fd5d86fa9dd5fb547fc9ea0` |

Compile with ECJ 3.26.0 (`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) and
Microsoft OpenJDK 17.0.20, targeting unpreverified class-file version 45.3:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/sprite-layer-classes tests/fixtures/java/SpriteLayerProof.java tests/fixtures/api-sprite/javax/microedition/lcdui/game/Layer.java tests/fixtures/api-sprite/javax/microedition/lcdui/game/Sprite.java tests/fixtures/api-lcdui/javax/microedition/lcdui/Graphics.java tests/fixtures/api-lcdui/javax/microedition/lcdui/Image.java
python tests/fixtures/generate_sprite_layer.py target/sprite-layer-classes
```

The original fixture checks inherited Layer position, movement, wrapping and
visibility through a `Layer` reference to a Sprite, plus Sprite frame
sequence ownership, selection, all eight transforms, reference
pixel positioning and transformed painting. The API contracts used are the
Oracle-hosted MIDP 2.0 JSR 118 public [Layer](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/game/Layer.html),
[Sprite](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/game/Sprite.html),
and [Graphics](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Graphics.html)
contracts. No VM or emulator implementation source, implementation-specific
design, or third-party fixture was used. The linked documentation terms and
any implementation-use grant remain unresolved; the fixture is not a
conformance claim.

The tests expect return value `42`, the exact transformed pixels in the
original test image, and successful checkpoint recovery of a Sprite and
`Sprite[]` in a different process before painting resumes.

## MIDP Sprite collision fixture

`sprite-collision-45_3.jar` contains only the original
`SpriteCollisionProof` class. The compile-only Layer, Sprite, Graphics and
Image declarations are original public API signatures and are excluded from
the archive. Source hashes use UTF-8 with LF normalization; class and archive
hashes cover the exact compiled and packaged bytes.

| Kind | Path | SHA-256 |
| --- | --- | --- |
| Source | `java/SpriteCollisionProof.java` | `035cd00ce4aa82b6d54d1fd9798a4a3636d59b31fcfd7101f7a5b73e09c53c31` |
| Compile-only API | `api-sprite/javax/microedition/lcdui/game/Layer.java` | `f8e07128e9646c20374c1b7ff3eb92c00726fc64c8854518598912e945f29692` |
| Compile-only API | `api-sprite-collision/javax/microedition/lcdui/game/Sprite.java` | `28f6fc7400fd7f1a4bd2156f05fd36ca2ab8a184e0cdd141db57fb2db0d843cd` |
| Compile-only API | `api-lcdui/javax/microedition/lcdui/Graphics.java` | `b9ca36e392f9c72fc4894344a312fef4e69c32c3e8b1cf7c997b7b1f04ff3170` |
| Compile-only API | `api-lcdui/javax/microedition/lcdui/Image.java` | `22009827535b20e4ae282ef2d86d5037a3bcf3745b90a1479f5fbfb9e0aa04bb` |
| Packager | `generate_sprite_collision.py` | `bda29ab5df11a8b946bffd48116057151ba41fc5ea089f96613ed329934b6a7e` |
| Class | `SpriteCollisionProof.class` | `441c58553979bba601b5fadc0fd0812df0ad2210974189e5341a0899bdf31c3e` |
| JAR | `sprite-collision-45_3.jar` (2,090 bytes) | `decc0794669e13eb8e0d2d79201061d1bb19b3960b958422eaa7e364d85e9ceb` |

Compile with ECJ 3.26.0 (`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) and
Microsoft OpenJDK 17.0.20, targeting unpreverified class-file version 45.3:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/sprite-collision-classes tests/fixtures/java/SpriteCollisionProof.java tests/fixtures/api-sprite/javax/microedition/lcdui/game/Layer.java tests/fixtures/api-sprite-collision/javax/microedition/lcdui/game/Sprite.java tests/fixtures/api-lcdui/javax/microedition/lcdui/Graphics.java tests/fixtures/api-lcdui/javax/microedition/lcdui/Image.java
python tests/fixtures/generate_sprite_collision.py target/sprite-collision-classes
```

The original guest fixture checks bounds versus opaque-pixel collisions,
frame selection, visibility, all eight transforms, custom and empty
collision rectangles, transparent pixels outside the frame, semitransparent
pixels, mutable opaque pixels, collision-rectangle copy behavior and the
specified null/negative-size exceptions.
Its checkpoint probe restores the custom rectangle in a different process.
The API basis is the Oracle-hosted MIDP 2.0 JSR 118 public
[Sprite](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/game/Sprite.html)
and [Image](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/lcdui/Image.html)
contracts. The linked documentation terms and any implementation-use grant
remain unresolved. No implementation source, sample program, SDK class or
third-party fixture was used; the fixture does not claim conformance.

## MIDP RecordStore integration fixture

`midp-rms-45_3.jar` contains only the original `RmsProof` application class.
The local declarations under `api-rms/` exist only to compile its calls and
checked exceptions; the RMS declarations and compiler are not packaged. The
fixture uses the Oracle-hosted MIDP 2.0 `RecordStore` Javadoc for public method
and exception signatures only: [RecordStore](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordStore.html).
Its linked [documentation license](https://docs.oracle.com/javame/license.html)
describes evaluation and a limited compliant-implementation grant; its
application to distributing this original fixture remains unresolved. This
fixture leaves the repository's RMS specification-use gate open and does not
claim distribution rights for specification material or Java ME conformance.

Compile with ECJ 3.26.0 (`v20210609-0549`, SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) and
Microsoft OpenJDK 17.0.20, targeting unpreverified class-file version 45.3:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/rms-classes tests/fixtures/java/RmsProof.java tests/fixtures/api-rms/javax/microedition/rms/RecordStore.java tests/fixtures/api-rms/javax/microedition/rms/RecordStoreException.java tests/fixtures/api-rms/javax/microedition/rms/RecordStoreFullException.java tests/fixtures/api-rms/javax/microedition/rms/RecordStoreNotFoundException.java tests/fixtures/api-rms/javax/microedition/rms/RecordStoreNotOpenException.java tests/fixtures/api-rms/javax/microedition/rms/InvalidRecordIDException.java
python tests/fixtures/generate_midp_rms.py target/rms-classes
```

`prepare()I` returns `15` after opening the named store twice, checking object
identity, adding the bytes `[0x12,0x23,0x34]` from an array slice plus a
zero-length record under distinct positive IDs, and closing one open reference
while retaining the other; the retained reference still reports two records.
The checkpoint boundary is after `prepare()I` and before `finish()I`.
`finish()I` returns `127` when all checks pass: count is two and copied record
data is `[0x12,0x23,0x34]`; mutating the returned copy leaves stored bytes
unchanged; the zero-length record reads as null; an offset update stores
`[0x44,0x55]`; deleting its positive ID leaves count one and a later read
raises `InvalidRecordIDException`; closing makes `getNumRecords()` raise
`RecordStoreNotOpenException`; reopening reports one record, then deleting it
leaves count zero; after close and `deleteRecordStore`, opening with
`createIfNecessary=false` raises `RecordStoreNotFoundException`. Failure paths
return negative stage codes. These results are fixture expectations, not
conformance evidence.

## MIDP large Class resource fixture

`large-class-resource.jar` packages two original MIDlets with one deterministic
1,738,360-byte resource stored using DEFLATE. The first MIDlet keeps the stream
coverage; the second allocates a same-sized guest byte array and fills it from
`Class.getResourceAsStream` under the selected heap profile. Both use the same
resource entry, so the archive contains no second large payload. The resource's
byte at index `i` is `(i * 73 + (i >> 8) * 11 + (i >> 16) * 37) & 255`;
the guest and Rust integration test compute expected bytes independently while
checking the stream and restored array. The manifest records normalized source,
API-stub, generator, class, resource and JAR hashes.

Use ECJ 3.26.0 (`v20210609-0549`, compiler SHA-256
`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`) with
Microsoft OpenJDK 17.0.20. The source staging step normalizes the original Java
inputs to LF; compile the original applications and local compile-only MIDlet
API declarations, then package both classes and the single generated resource:

```text
python tests/fixtures/prepare_large_class_resource_input.py
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -warn:none -d target/expanded-array-fixture-classes target/large-class-resource-input/tests/fixtures/java/ResourceMidlet.java target/large-class-resource-input/tests/fixtures/java/LargeResourceArrayMidlet.java target/large-class-resource-input/tests/fixtures/api-lifecycle/javax/microedition/midlet/MIDlet.java target/large-class-resource-input/tests/fixtures/api-lifecycle/javax/microedition/midlet/MIDletStateChangeException.java
python tests/fixtures/generate_large_class_resource.py target/expanded-array-fixture-classes
```

Python 3.14.4 and zlib 1.3.1.zlib-ng produced the committed 26,628-byte JAR;
its SHA-256 and the exact source, class and uncompressed-resource hashes are in
`manifest.json`. MIDlet-1 keeps both results typed as `InputStream`; it checks
independent cursors, a ranged read with untouched sentinels, available, negative
and `Long.MAX_VALUE` skip, mark/reset after reading past the mark limit, the
existing byte-array-stream close behavior, and EOF. MIDlet-2 allocates a
1,738,360-byte array and fills it through ranged `InputStream.read`; the test
checks all array bytes, checkpoints while the nonempty array is retained,
restores it in a fresh process, and confirms that the same allocation fails
under the Legacy heap profile. Contract references are the public
[CLDC 1.1 InputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/InputStream.html)
methods and [MIDP Application Resource Files](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/java/lang/package-summary.html#package_description).
This is a focused VM behavior fixture, not a conformance claim.

## CLDC 1.1 Random guest proof

`random-guest-48_0.jar` packages only the two original class outputs from
`java/RandomGuestProof.java`; no Java library classes or API stubs are included.
The source uses the public `java.util.Random` signatures available from the
installed host JRE for compilation. It does not use host runtime output as the
expected oracle. The CLDC 1.1 Random API is the contract source for member
signatures and the prescribed generator sequence.

Compile directly with ECJ 3.26.0 and Java 17, without rewriting class headers or
Code attributes:

```text
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -warn:none -d target/random-guest-classes tests/fixtures/java/RandomGuestProof.java
python tests/fixtures/generate_random_guest.py target/random-guest-classes
```

The resulting classes are version 48.0 and are not preverified. The fixture
checks seeded `nextInt`/`nextLong`, reseeding, float/double range, bounded
integers and the nonpositive-bound exception, on-demand `Random[]` admission,
virtual `next` and `setSeed`
overrides (including constructor dispatch), `next` and `setSeed` calls blocked
by another guest thread holding the same Random monitor, no-argument
construction using an injected guest wall clock, and Random state restored
between separate test processes. `tests/random_guest_tests.rs` drives these
cases. The outputs are behavior expectations for this VM, not Java ME
conformance evidence.

## CLDC Byte fixture

`BoxedByteProof.class` is an original GPL-3.0-only CLDC guest probe compiled
with ECJ 3.26.0 (`ac0ba5876eaf7ebb47749a0d1be179c51f194b9dd0b875d1c09e1b530f5a2db5`)
using Microsoft OpenJDK 17.0.20. It is class-file version 45.3 without
preverification. Rebuild with:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:none -encoding UTF-8 -d target/boxed-byte-classes tests/fixtures/java/BoxedByteProof.java
```

The 1,425-byte class SHA-256 is
`0123966e6cfff77e019e9dd0e87cb2d2ae20369e36b335b9e6668d26c33b9a7b`;
the normalized source SHA-256 is
`1f733caba3dc44adc9750391ac618607b9d477a0ad0060e691f3a464539c3687`.
`tests/boxed_integral_tests.rs` checks signed endpoints, decimal and radix
parsing, invalid syntax/radix/range, exact wrapper identity and equality,
signed hash/text results, null-receiver failure, and a caught parse failure
restored with its aliases in a fresh process.

## MIDP 2.0 HTTP GET fixture

`midp-http-get-45_3.jar` contains only the original `HttpGetProof.class`.
The local GCF and `HttpConnection` declarations under `api-http/` are
compile-only and are not packaged. The manifest records normalized source,
API declaration, generator, class and JAR hashes. Rebuild with ECJ 3.26.0 and
Microsoft OpenJDK 17.0.20:

```text
java -jar ecj-3.26.0.jar -1.3 -g:none -warn:-unused -warn:-serial -d target/http-get-classes tests/fixtures/java/HttpGetProof.java tests/fixtures/api-http/javax/microedition/io/Connection.java tests/fixtures/api-http/javax/microedition/io/InputConnection.java tests/fixtures/api-http/javax/microedition/io/OutputConnection.java tests/fixtures/api-http/javax/microedition/io/StreamConnection.java tests/fixtures/api-http/javax/microedition/io/ContentConnection.java tests/fixtures/api-http/javax/microedition/io/HttpConnection.java tests/fixtures/api-http/javax/microedition/io/Connector.java tests/fixtures/api-http/javax/microedition/io/ConnectionNotFoundException.java
python tests/fixtures/generate_http_get.py target/http-get-classes
```

`tests/http_connection_tests.rs` attaches only in-memory test transports; these
tests never access a network. The guest checks HTTP URL decomposition, delayed
request dispatch, the response status/message/body and stream cursor, denial
without an attached adapter, and unsupported schemes/modes. A fresh OS process
restores the partially read body and cursor and confirms that it does not call
the replacement transport. A separate host-boundary test rejects a body larger
than the 1 MiB limit.

This fixture covers a limited MIDP 2.0 `HttpConnection` GET subset. Calls for
response headers/dates, content type/encoding, request properties, and output
streams are rejected during preparation; they do not return synthetic missing
metadata. Methods other than GET are outside this slice. The adapter runs synchronously; the
committed response is checkpointed, but restoring an older image after a
process failure between server receipt and the next checkpoint can repeat a
GET. This proves local response recovery, not exactly-once delivery or MIDP
conformance. Contract sources are the public [CLDC 1.1 Connector API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/javax/microedition/io/Connector.html)
and [MIDP 2.0 HttpConnection API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/io/HttpConnection.html).

## MIDP 2.0 RecordEnumeration fixture

`midp-rms-enumeration-45_3.jar` contains only the original
`RmsEnumerationProof.class`. The declarations under `api-rms-enumeration/`
and the checked-exception declarations under `api-rms/` are compile-only.
The fixture exercises filtered and comparator-ordered enumeration, stable
equal-key ordering, both cursor directions, rebuild, destroy, current record
data, callback array isolation, reentrant store mutation, callback exceptions,
behavior after closing and reopening the store, and `IllegalStateException`
after destruction even when the store has closed. It also checks live refresh
after add, set and delete; stopping and resuming updates; reentrant mutation
during a refresh; zero-length records as empty callback/result arrays; and a
fresh-process checkpoint inside a live filter callback.

Snapshot capture and live refresh are bounded by the existing RMS quotas: 256
records, 64 KiB per record, and 256 KiB of captured index state. Mutations
refresh enabled enumerations after the store operation commits. Reentrant
mutations during a filter/comparator callback are picked up after that build
finishes. Scheduler contexts may build a newer store revision while an older
callback is suspended; the older result is discarded if the store revision
changed. Refresh and callback-failure handling are scoped to the affected
store, so a failed callback does not disable an independent store's in-flight
enumeration. The project preserves the next surviving record ID as its cursor
anchor during automatic refresh, falling back to a surviving previous ID or
the end; MIDP 2.0 does not specify cursor placement for this update case. An
automatic-refresh callback exception propagates after any committed store
mutation and disables live updates for stale enumerations. A failed manual
rebuild leaves an already-current enumeration's live status unchanged. Closing
the last store handle stops updates.
`tests/rms_enumeration_guest_tests.rs` checks these behaviors, concurrent
revision ownership, store-local callback failure, and checkpoint recovery;
these are project expectations, not a conformance claim.

The public contract references are the MIDP 2.0 JSR 118 APIs for
[RecordEnumeration](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordEnumeration.html),
[RecordStore](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordStore.html),
[RecordFilter](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordFilter.html), and
[RecordComparator](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/rms/RecordComparator.html).
The specification documentation terms and any implementation-use grant remain
unresolved.

## MIDP 2.0 platformRequest fixture

`platform-request-48_0.jar` contains the original `PlatformRequestMidlet` and
no compile-only API classes. Build the sources after normalizing them to UTF-8
LF with ECJ 3.26.0 and Microsoft OpenJDK 17.0.20:

```text
java -jar ecj-3.26.0.jar -source 1.4 -target 1.4 -g:none -warn:none -d target/platform-request-classes tests/fixtures/java/PlatformRequestMidlet.java tests/fixtures/java-platform-request/javax/microedition/midlet/MIDlet.java tests/fixtures/java-platform-request/javax/microedition/io/ConnectionNotFoundException.java
python tests/fixtures/generate_platform_request.py target/platform-request-classes
```

The compile-only MIDlet and `ConnectionNotFoundException` declarations are
excluded from the JAR. The class file is version 48.0, 1,169 bytes, without
preverification; its SHA-256 is
`f30dbdad26a495fef458247dc3e648b02ab5dcf911890b809d3b0a69c6019242`.
The source hashes and deterministic 1,321-byte JAR hash are recorded in
`manifest.json`. The guest checks immediate versus after-exit results,
unsupported and null URL exceptions, empty-string cancellation and
latest-after-exit replacement. Its final two consecutive concurrent calls are
both accepted by the host ingress during one multi-instruction drive and can
be independently accepted/declined by the fake permission handler. The
separate-process case restores a pending after-exit request without host
dispatch, requires explicit acknowledgment after destruction, then restores
the acknowledged state without replay. The adapter only records test actions;
it never opens a resource or makes a device request. These are project
behavior checks, not MIDP conformance or host UI evidence. The public behavior basis is the
[MIDP 2.0 MIDlet API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/midlet/MIDlet.html)
and [ConnectionNotFoundException API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/io/ConnectionNotFoundException.html).
