# Morrow by Endermost

Your worlds. Your way.

Morrow is a native Minecraft launcher focused on local control, a modern interface, instances, mod discovery and personalization. Alpha 0.1.0-alpha.1 is a Windows x64 release candidate. Online account services are not included in the initial alpha. Username-only local profiles require an existing legitimate, owned-game installation; missing game files are never fetched by a username-only launch. Mod management and LAN/offline play from local files remain available.

- Website: https://morrow.endermost.space
- Source: https://github.com/Endermost/Morrow
- License: GPL-3.0-or-later; see LICENSE and THIRD_PARTY_NOTICES.

## Build from source

Use Rust and the installed Windows MSVC/C++ build tools; native assets include the generated Morrow client pack. The original corresponding Java source and build tools remain in mod/. Default local build: `cargo build --locked -p arctic-app`. Release build: `cargo build --locked --release -p arctic-app --features morrow-signed-updates`. Public release activation also requires the Morrow-owned public trust configuration described in crates/morrow-updater/RELEASE-INTEGRATION.md; never use fixture keys for public binaries. The custom installer source and build steps are supplied with the release corresponding source.

## Attribution

Morrow is independently maintained and derived from Arctic Launcher (v0.7.13, brksfrb and contributors), under GPL-3.0-or-later. Original copyrights, applicable notices and source are preserved. Original source notices and upstream branding policy are preserved for attribution; the original project is not a Morrow service. Morrow is not affiliated with or endorsed by the original project, Mojang or Microsoft. Minecraft is a trademark of its owners.