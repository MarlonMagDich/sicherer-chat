Vendored sysinfo 0.38.4 (MIT, crates.io) for Sicherer Chat BA-22: the only change is
`open_files` in src/unix/apple/process.rs returning None on non-macOS Apple targets, because
libc has proc_pidinfo only for macOS and the crate does not build for iOS otherwise. Pulled in
by arti-client 0.49 -> tor-memquota (^0.38.4). Drop this patch once Arti depends on a fixed
sysinfo.
