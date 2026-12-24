# SDK6B save reader baseline

Producer `7a89b85a`, Windows x64, default features, generic device, 16×24.
Use the [reference generator](../reference_saves.rs) with `KILOX_REFERENCE_OUT`
pointing to a new temporary directory and run
`cargo test --locked -p kilox-ffi --test reference_saves -- --ignored`.
Compare the output separately. Retain this baseline for future readers.
Constructor and activation use embedding-budget, active/paused/records use
android-embedding, UI uses lcdui-widgets and request uses platform-request.

## SHA-256 inputs and outputs

```text
25b8160c3bc67487e5fd7333196bcbb347895acb2da3b2ad3db68382e26b6586  android-embedding.jar
2dd13a55b57d67bb8e6c454157ad2c1c6bcc136eca39fbba15849c724ac46d52  embedding-budget-48_0.jar
f64dd7ee13bc14fafdc7598093a6a0ddabeafcddfe474945e7451a751f0840fb  lcdui-widgets-48_0.jar
aa2bdb4a41af2c6ee5e30ffd97d244b9b36d0b0dff0d2c2f3a759e9bf1053672  platform-request-48_0.jar
08614281258a05c6def1cf8ea6980d7c2b0607c9dcaa1a4925fcd4522c48b11d  activation.bin
a858290c3f53e969e859681a51895360dd6b04274bdcecb02bdf63193f3fcd1a  active.bin
f11a628b9cda37597085a7c192b18ddcc7f01ce718f8b59a997d07bfb4f9119a  constructor.bin
01cf7b5d523997659839ab987b80ce919843669c4fc6eaf3dab96e812133855a  paused.bin
61c6ba0fb87e1687c91bb288d236406c9da5bb356b5b1dd565151153e8c9f033  records.bin
75a5e3e2f20bb5efe54c0baaccaa6e8aefe0a5be1becf24dad1091fc0f2c9307  request.bin
27eae626e8498f4300c605f759027ff93e717784e9f9cb2cbf6971ca35b3b90b  ui.bin
```
