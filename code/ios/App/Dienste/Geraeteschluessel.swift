import CryptoKit
import Foundation
import ChatLogik
import Klient
import LocalAuthentication
import Security

/// Device key in the Secure Enclave (`Plattformschluessel`): wraps the 32-byte key-encryption key
/// of the store with ECIES (P-256, X9.63 SHA-256, AES-GCM). The private key never leaves the
/// enclave, is usable only after Face ID / Touch ID of the currently enrolled biometry and is
/// `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`: never synced (no iCloud Keychain), never in a
/// backup, gone on a new phone. Re-enrolling Face ID invalidates it → unlock with passphrase.
final class Geraeteschluessel: Plattformschluessel, @unchecked Sendable {
    private static let kennung = Data("de.marlonmagdich.chat.geraeteschluessel".utf8)
    private static let verfahren = SecKeyAlgorithm.eciesEncryptionCofactorVariableIVX963SHA256AESGCM

    /// Secure Enclave present and biometry enrolled (not on the simulator).
    static var verfuegbar: Bool {
        var fehler: NSError?
        return SecureEnclave.isAvailable
            && LAContext().canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &fehler)
    }

    /// „Face ID“ / „Touch ID“ for texts.
    static var biometrieName: String {
        let k = LAContext()
        _ = k.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil)
        switch k.biometryType {
        case .touchID: return "Touch ID"
        case .opticID: return "Optic ID"
        default: return "Face ID"
        }
    }

    /// Asks for biometry right when the user sets it up (AE-17): the system permission prompt
    /// („Darf … Face ID verwenden?“) and a first scan happen here, not at the first unlock.
    /// nil = granted, "" = cancelled, otherwise a German error text.
    static func freigeben() async -> String? {
        let k = LAContext()
        k.localizedCancelTitle = "Abbrechen"
        var fehler: NSError?
        guard k.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &fehler) else {
            if fehler?.code == LAError.biometryNotAvailable.rawValue {
                return "\(biometrieName) ist für Sicherer Chat nicht erlaubt. Du kannst es in den iOS-Einstellungen unter „Sicherer Chat“ erlauben."
            }
            return "Auf diesem iPhone ist kein \(biometrieName) eingerichtet."
        }
        do {
            _ = try await k.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics,
                                           localizedReason: "\(biometrieName) zum Entsperren von Sicherer Chat einrichten")
            return nil
        } catch let e as LAError where [.userCancel, .systemCancel, .appCancel, .userFallback].contains(e.code) {
            return ""
        } catch {
            return "\(biometrieName) hat nicht geklappt. Bitte versuche es noch einmal."
        }
    }

    /// Attributes of the private key; exposed for the review check (not synced, no backup).
    static func schluesselAttribute() throws -> [String: Any] {
        guard let zugriff = Schluesselattribute.zugriff() else {
            throw Geraeteschluessel.fehler("Der Geräteschlüssel ließ sich nicht anlegen.")
        }
        return Schluesselattribute.geraeteschluessel(kennung: kennung, zugriff: zugriff)
    }

    func verpacken(daten: Data) throws -> Data {
        let privat = try vorhandener(kontext: nil) ?? anlegen()
        guard let oeffentlich = SecKeyCopyPublicKey(privat) else {
            throw Self.fehler("Der Geräteschlüssel ist nicht lesbar.")
        }
        var fehler: Unmanaged<CFError>?
        guard let v = SecKeyCreateEncryptedData(oeffentlich, Self.verfahren, daten as CFData, &fehler) else {
            throw Self.fehler("Verschlüsseln mit dem Geräteschlüssel ist fehlgeschlagen.")
        }
        return v as Data
    }

    func entpacken(verpackt: Data) throws -> Data {
        let kontext = LAContext()
        kontext.localizedReason = "Sicherer Chat entsperren"
        kontext.localizedCancelTitle = "Passphrase verwenden"
        guard let privat = try vorhandener(kontext: kontext) else {
            throw Self.fehler("Auf diesem Gerät ist kein Geräteschlüssel mehr vorhanden. Bitte mit der Passphrase entsperren.")
        }
        var fehler: Unmanaged<CFError>?
        // Runs on a Rust worker thread; blocks there until the biometric prompt is answered.
        guard let d = SecKeyCreateDecryptedData(privat, Self.verfahren, verpackt as CFData, &fehler) else {
            let code = (fehler?.takeRetainedValue()).map { CFErrorGetCode($0) } ?? 0
            // errSecUserCanceled, LAError.userCancel/.userFallback/.systemCancel/.appCancel
            if [Int(errSecUserCanceled), -2, -3, -4, -9].contains(code) { throw PlattformFehler.Abgebrochen }
            throw Self.fehler("entpacken: \(code)")
        }
        return d as Data
    }

    func loeschen() {
        SecItemDelete([
            kSecClass as String: kSecClassKey,
            kSecAttrApplicationTag as String: Self.kennung,
        ] as CFDictionary)
    }

    private func vorhandener(kontext: LAContext?) throws -> SecKey? {
        var abfrage: [String: Any] = [
            kSecClass as String: kSecClassKey,
            kSecAttrApplicationTag as String: Self.kennung,
            kSecAttrKeyType as String: kSecAttrKeyTypeECSECPrimeRandom,
            kSecReturnRef as String: true,
        ]
        if let kontext { abfrage[kSecUseAuthenticationContext as String] = kontext }
        var ergebnis: CFTypeRef?
        let status = SecItemCopyMatching(abfrage as CFDictionary, &ergebnis)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let ergebnis else {
            throw Self.fehler("Der Geräteschlüssel ist nicht lesbar.")
        }
        return (ergebnis as! SecKey)
    }

    private func anlegen() throws -> SecKey {
        guard Self.verfuegbar else {
            throw Self.fehler("Dieses Gerät hat kein \(Self.biometrieName) eingerichtet.")
        }
        var fehler: Unmanaged<CFError>?
        guard let k = SecKeyCreateRandomKey(try Self.schluesselAttribute() as CFDictionary, &fehler) else {
            throw Self.fehler("Der Geräteschlüssel ließ sich nicht anlegen.")
        }
        return k
    }

    /// The core shows its own German text for platform errors; `grund` is only for its log.
    static func fehler(_ grund: String) -> PlattformFehler { .Fehlgeschlagen(grund: grund) }
}
