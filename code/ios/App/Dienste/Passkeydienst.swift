import AuthenticationServices
import CryptoKit
import Foundation
import Klient
import UIKit

/// Passkeys with the WebAuthn PRF extension (`Passkeys`): the PRF output wraps the store key.
/// Uses `ASAuthorizationPlatformPublicKeyCredentialProvider` (relying party = the chat domain,
/// associated domain `webcredentials:chat.marlonmagdich.de`). PRF needs iOS 18; on older systems
/// or with a credential manager without PRF the option is not offered (`verfuegbar`) or the
/// core gets an error. Platform passkeys may sync through iCloud Keychain or another credential
/// manager – the unlock screen says so (T05). The core calls these methods on a worker thread;
/// they block there while the system sheet runs on the main thread.
final class Passkeydienst: NSObject, Passkeys, @unchecked Sendable {
    static let rp = "chat.marlonmagdich.de"

    /// PRF support of the system (iOS 18+). Whether the chosen authenticator supports it shows
    /// only when it is used.
    static var verfuegbar: Bool {
        if #available(iOS 18.0, *) { return true }
        return false
    }

    /// Account name shown in the passkey manager (set after unlock/registration).
    var kontoName = "Sicherer Chat"

    func anlegen(eingabe: Data) throws -> PasskeyAntwort {
        guard #available(iOS 18.0, *) else { throw Self.fehler("PRF erst ab iOS 18") }
        let anbieter = ASAuthorizationPlatformPublicKeyCredentialProvider(relyingPartyIdentifier: Self.rp)
        let anfrage = anbieter.createCredentialRegistrationRequest(
            challenge: Self.zufall(32), name: kontoName, userID: Self.zufall(16))
        anfrage.prf = .inputValues(.init(saltInput1: eingabe))
        let ergebnis = try Ablauf.ausfuehren(anfrage)
        guard let reg = ergebnis as? ASAuthorizationPlatformPublicKeyCredentialRegistration else {
            throw Self.fehler("unerwartete Antwort")
        }
        if let erste = reg.prf?.first {
            return PasskeyAntwort(credentialId: reg.credentialID, prf: Self.bytes(erste))
        }
        guard reg.prf?.isSupported == true else {
            throw Self.fehler("Passkey ohne PRF")
        }
        // Some authenticators evaluate PRF only on assertion: follow-up assertion.
        return try pruefen(erlaubt: [reg.credentialID], eingabe: eingabe)
    }

    func pruefen(erlaubt: [Data], eingabe: Data) throws -> PasskeyAntwort {
        guard #available(iOS 18.0, *) else { throw Self.fehler("PRF erst ab iOS 18") }
        let anbieter = ASAuthorizationPlatformPublicKeyCredentialProvider(relyingPartyIdentifier: Self.rp)
        let anfrage = anbieter.createCredentialAssertionRequest(challenge: Self.zufall(32))
        anfrage.allowedCredentials = erlaubt.map { ASAuthorizationPlatformPublicKeyCredentialDescriptor(credentialID: $0) }
        anfrage.prf = .inputValues(.init(saltInput1: eingabe))
        let ergebnis = try Ablauf.ausfuehren(anfrage)
        guard let a = ergebnis as? ASAuthorizationPlatformPublicKeyCredentialAssertion,
              let erste = a.prf?.first else {
            throw Self.fehler("Passkey ohne PRF")
        }
        return PasskeyAntwort(credentialId: a.credentialID, prf: Self.bytes(erste))
    }

    private static func bytes(_ k: SymmetricKey) -> Data { k.withUnsafeBytes { Data($0) } }

    private static func zufall(_ n: Int) -> Data {
        var d = Data(count: n)
        _ = d.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, n, $0.baseAddress!) }
        return d
    }

    static func fehler(_ grund: String) -> PlattformFehler { .Fehlgeschlagen(grund: grund) }

    /// One authorization run on the main thread; the calling worker thread waits for it.
    private final class Ablauf: NSObject, ASAuthorizationControllerDelegate,
        ASAuthorizationControllerPresentationContextProviding {
        private let fertig = DispatchSemaphore(value: 0)
        private var ergebnis: Result<ASAuthorizationCredential, PlattformFehler> = .failure(.Abgebrochen)
        private var steuerung: ASAuthorizationController?

        static func ausfuehren(_ anfrage: ASAuthorizationRequest) throws -> ASAuthorizationCredential {
            precondition(!Thread.isMainThread, "Passkeys nicht auf dem Hauptthread aufrufen")
            let a = Ablauf()
            DispatchQueue.main.async {
                let s = ASAuthorizationController(authorizationRequests: [anfrage])
                s.delegate = a
                s.presentationContextProvider = a
                a.steuerung = s
                s.performRequests()
            }
            a.fertig.wait()
            return try a.ergebnis.get()
        }

        func authorizationController(controller: ASAuthorizationController,
                                     didCompleteWithAuthorization authorization: ASAuthorization) {
            ergebnis = .success(authorization.credential)
            fertig.signal()
        }

        func authorizationController(controller: ASAuthorizationController, didCompleteWithError error: Error) {
            if let e = error as? ASAuthorizationError, e.code == .canceled {
                ergebnis = .failure(.Abgebrochen)
            } else {
                ergebnis = .failure(.Fehlgeschlagen(grund: "\(error)"))
            }
            fertig.signal()
        }

        func presentationAnchor(for controller: ASAuthorizationController) -> ASPresentationAnchor {
            let szenen = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            return szenen.flatMap(\.windows).first(where: \.isKeyWindow) ?? ASPresentationAnchor()
        }
    }
}
