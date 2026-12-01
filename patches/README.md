# XCoding Desktop Patches

This directory contains locally patched copies of upstream crates used by the
Tauri Desktop shell. Each crate is a snapshot from the cargo registry with
XCoding-specific modifications applied.

> Compatibility floor: `tao >= 0.37.0` is required. Tao 0.35.x can deadlock the
> UI thread when `PeekMessageW` re-enters keyboard handling while the global
> `KEY_EVENT_BUILDERS` mutex is held.

## Why patch?

XCoding needs `print_to_pdf` on the Tauri `Webview` to export browser content
as PDF using the native WebView2 `PrintToPdf` COM API. Upstream wry/tauri do
not expose this capability.

## Modified crates

| Crate | Version | Modification |
|-------|---------|-------------|
| wry | 0.57.1 | Added `print_to_pdf` to `InnerWebView` and `WebView` using `ICoreWebView2_7::PrintToPdf` |
| tauri-runtime | 2.12.2 | Added `print_to_pdf` to `WebviewDispatch` trait |
| tauri-runtime-wry | 2.12.3 | Added `WebviewMessage::PrintToPdf` variant, dispatcher impl, and event loop handler |
| tauri | 2.12.5 | Added `print_to_pdf` to public `Webview<R>` and mock runtime |

## How to refresh

After `cargo update` changes the upstream versions:

1. Run `scripts/copy-patched-crates.ps1` to copy the new versions from the cargo registry.
2. Re-apply the `print_to_pdf` modifications to the new sources.
3. Update the version numbers in `[patch.crates-io]` in `apps/desktop/src-tauri/Cargo.toml`.
4. Update this README with the new versions.
