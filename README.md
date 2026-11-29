# Joinwright

Joinwright is an open-source, AI-driven furniture CAD written in Rust. I describe a piece of furniture to an AI assistant, and Joinwright turns that description into an exact, validated design with a cut list, a hardware list, part labels and IKEA-style step-by-step assembly instructions.

I started it to support a friend's made-to-order furniture business, and I'm building it in the open so other makers can use it too.

## Status

Design phase. The approved design is in [docs/design/2026-11-29-joinwright-design.md](docs/design/2026-11-29-joinwright-design.md). Phase 1, a complete slice for cabinets and bookcases, is next.

## How it works

- **The AI never does geometry.** It states intent, such as "a 1200 wide bookcase in 18 mm white melamine with a grooved back". A deterministic Rust engine computes every dimension, every hole and every assembly step.
- **Every change is validated.** Collisions, edge distances, sheet sizes, hardware fit and shelf sag are checked on every edit. A change that breaks a rule is rejected with a clear explanation, so the AI can correct itself.
- **Any MCP client works.** Claude, ChatGPT, Cursor, VS Code, Gemini CLI and others can drive Joinwright through its MCP server.
- **A desktop app shows the design live.** I can watch the piece build up and adjust it by hand, and hand edits go through the same checks as AI edits.
- **Exact geometry.** Lengths are stored as integer micrometers, and the OpenCascade kernel (through the `cadrum` crate) handles solids, STEP export and line drawings.

## Planned outputs

- Cut list and sheet layouts
- Hardware list
- Part label sheet
- Assembly booklets in three styles: client, workshop and installer
- STEP and glTF export
- DXF for CNC (a later add-on)

## Languages

English and Russian at launch. Adding a language means adding a translation file.

## License

Joinwright is dual licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

### Third-party notice

Joinwright links the OpenCascade Technology (OCCT) kernel, licensed under the LGPL 2.1, through the `cadrum` crate. Joinwright's full source is public, so anyone can rebuild it against a modified OCCT.
