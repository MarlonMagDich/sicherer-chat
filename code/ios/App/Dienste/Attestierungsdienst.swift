import DeviceCheck
import Foundation
import MachO
import Klient

/// App Attest client (`Attestierung`, BA-21): a fresh App Attest key per registration/pairing,
/// attested over the SHA-256 the core passes (hash of the signed server message). `warnung` is
/// the result of the own jailbreak checks (Geraetepruefung); the server stores only the level.
final class Attestierungsdienst: Attestierung, @unchecked Sendable {
    /// App Attest works on real devices only (not in the simulator).
    static var verfuegbar: Bool { DCAppAttestService.shared.isSupported }

    func attestieren(clientDatenHash: Data) throws -> AttestNachweis {
        let dienst = DCAppAttestService.shared
        guard dienst.isSupported else { throw PlattformFehler.Fehlgeschlagen(grund: "App Attest nicht verfügbar") }
        let id: String = try Self.warten { fertig in dienst.generateKey(completionHandler: fertig) }
        let objekt: Data = try Self.warten { fertig in
            dienst.attestKey(id, clientDataHash: clientDatenHash, completionHandler: fertig)
        }
        return AttestNachweis(art: "apple", daten: objekt.base64EncodedString(),
                              warnung: Geraetepruefung.verdacht)
    }

    /// Bridges a completion-handler API to the synchronous callback (worker thread).
    private static func warten<T>(_ start: (@escaping (T?, Error?) -> Void) -> Void) throws -> T {
        let s = DispatchSemaphore(value: 0)
        var wert: T?
        var fehler: Error?
        start { w, f in
            wert = w
            fehler = f
            s.signal()
        }
        s.wait()
        guard let wert else {
            throw PlattformFehler.Fehlgeschlagen(grund: "App Attest: \(fehler.map { "\($0)" } ?? "leer")")
        }
        return wert
    }
}

/// Jailbreak checks (BA-23/T04): App Attest availability plus own heuristics (files of
/// jailbreak tools, writable system area, injected libraries). A clean result proves nothing –
/// the honest warning text says so; the server-side App Attest check stays the real proof.
enum Geraetepruefung {
    static var verdacht: Bool {
        #if targetEnvironment(simulator)
        return false
        #else
        // Every device that runs iOS 17 supports App Attest; missing support means a tampered system.
        if !DCAppAttestService.shared.isSupported { return true }
        return dateien || schreibbar || eingeschleust
        #endif
    }

    private static var dateien: Bool {
        let pfade = [
            "/Applications/Cydia.app", "/Applications/Sileo.app", "/Applications/Zebra.app", "/var/jb",
            "/private/var/lib/apt", "/usr/sbin/sshd", "/bin/bash", "/etc/apt", "/private/var/stash",
            "/usr/lib/TweakInject", "/Library/MobileSubstrate/MobileSubstrate.dylib", "/var/binpack",
            "/private/preboot/jb",
        ]
        return pfade.contains(where: { FileManager.default.fileExists(atPath: $0) })
    }

    /// Outside its sandbox an app cannot write – unless the device is jailbroken.
    private static var schreibbar: Bool {
        let probe = "/private/jailbreak-probe-\(UUID().uuidString)"
        guard (try? "x".write(toFile: probe, atomically: true, encoding: .utf8)) != nil else { return false }
        try? FileManager.default.removeItem(atPath: probe)
        return true
    }

    /// Hooking frameworks loaded into this process (tweak injection, Frida).
    private static var eingeschleust: Bool {
        if ProcessInfo.processInfo.environment["DYLD_INSERT_LIBRARIES"] != nil { return true }
        let verdaechtig = ["mobilesubstrate", "substrate", "substitute", "libhooker", "ellekit", "tweakinject",
                           "frida", "cycript", "systemhook"]
        for i in 0..<_dyld_image_count() {
            guard let c = _dyld_get_image_name(i) else { continue }
            let name = String(cString: c).lowercased()
            if verdaechtig.contains(where: { name.contains($0) }) { return true }
        }
        return false
    }
}
