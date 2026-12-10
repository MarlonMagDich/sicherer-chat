#if canImport(Security)
import Foundation
import Security

/// Keychain attributes of the Secure Enclave device key (BA-23 review „keys never leave the device“):
/// `ThisDeviceOnly` and not synchronizable, so the key is never in iCloud Keychain or a backup.
/// Pure, so `SchluesselattributeTests` can assert it without a Secure Enclave.
public enum Schluesselattribute {
    /// Accessibility class of the access control (no iCloud sync, no backup, gone on a new phone).
    public static let zugriffsklasse: CFString = kSecAttrAccessibleWhenUnlockedThisDeviceOnly

    /// Access control: usable only on this device, after the currently enrolled biometry.
    public static func zugriff() -> SecAccessControl? {
        SecAccessControlCreateWithFlags(nil, zugriffsklasse, [.privateKeyUsage, .biometryCurrentSet], nil)
    }

    /// Attributes for `SecKeyCreateRandomKey`.
    public static func geraeteschluessel(kennung: Data, zugriff: SecAccessControl) -> [String: Any] {
        [
            kSecAttrKeyType as String: kSecAttrKeyTypeECSECPrimeRandom,
            kSecAttrKeySizeInBits as String: 256,
            kSecAttrTokenID as String: kSecAttrTokenIDSecureEnclave,
            kSecAttrSynchronizable as String: false,
            kSecPrivateKeyAttrs as String: [
                kSecAttrIsPermanent as String: true,
                kSecAttrApplicationTag as String: kennung,
                kSecAttrAccessControl as String: zugriff,
            ] as [String: Any],
        ]
    }
}
#endif
