import DeviceCheck
import Foundation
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

/// Simple jailbreak heuristics (BA-23 extends warning and setting). A clean result proves
/// nothing; App Attest is the real check.
enum Geraetepruefung {
    static var verdacht: Bool {
        #if targetEnvironment(simulator)
        return false
        #else
        let pfade = [
            "/Applications/Cydia.app", "/Applications/Sileo.app", "/var/jb", "/private/var/lib/apt",
            "/usr/sbin/sshd", "/bin/bash", "/etc/apt", "/private/var/stash",
        ]
        if pfade.contains(where: { FileManager.default.fileExists(atPath: $0) }) { return true }
        let probe = "/private/jailbreak-probe-\(UUID().uuidString)"
        if (try? "x".write(toFile: probe, atomically: true, encoding: .utf8)) != nil {
            try? FileManager.default.removeItem(atPath: probe)
            return true
        }
        return false
        #endif
    }
}
