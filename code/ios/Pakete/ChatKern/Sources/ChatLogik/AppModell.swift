import Foundation
import Klient
import Observation

/// Top-level app state: which screen family is shown and the live core. Views observe
/// `phase` and the change counters (bumped by the core's `Beobachter` callbacks) to reload.
@MainActor
@Observable
public final class AppModell {
    public enum Phase: Equatable {
        /// Core is being opened.
        case start
        /// No account on this device: register or link to an existing account.
        case willkommen
        case registrieren
        case koppeln
        /// Store closed: unlock screen.
        case gesperrt
        /// First start after registration: tutorial.
        case einfuehrung
        case offen
        /// The core could not be created (e.g. storage error).
        case defekt(String)
    }

    public internal(set) var phase: Phase = .start
    public internal(set) var klient: Klient? {
        didSet { chatliste = klient.map { Chatliste(klient: $0) } }
    }
    /// Stored chats, read before the fetch (D-44); a new, empty one after every lock.
    public private(set) var chatliste: Chatliste?
    /// Bumped when contacts / any chat / Tor state changed.
    public private(set) var kontakteStand = 0
    public private(set) var chatStand = 0
    /// Changes per chat: an open chat reloads on its own count, so an event of another chat right
    /// after cannot hide it.
    public private(set) var chatStaende: [String: Int] = [:]
    /// Names of the members typing right now, per chat (AE-23).
    public private(set) var tippende: [String: [String]] = [:]
    public private(set) var tor: TorStatus?
    /// Tor is still bootstrapping (progress bar above the screens, D-34).
    public var torLaedt: Bool { tor.map { $0.phase == .startet || $0.phase == .blockiert } ?? false }
    /// Tor connected (or a local test server without Tor): the app opens only then (AE-23).
    public var torBereit: Bool { tor.map { $0.phase == .bereit || $0.phase == .aus } ?? false }
    /// The user closed „Verbindungsprobleme“ for the current failure; a new failure shows it again.
    public private(set) var torProblemGeschlossen = false
    /// „Verbindungsprobleme“ as a sheet: Tor failed or timed out (90 s, core) and the user has not
    /// closed it. Ends by itself once Tor is ready.
    public var torProblemZeigen: Bool { tor?.phase == .fehler && !torProblemGeschlossen }
    /// A retry is running (button shows progress).
    public private(set) var torVersuchLaeuft = false
    /// Shown once after a remote wipe or account deletion on the welcome screen.
    public var hinweis: String?
    /// APNs device token (hex) of this app installation, once iOS handed it over.
    public private(set) var pushToken: String?
    /// Notification settings of this device (BA-30): on/off and alert sound.
    public let benachrichtigungen: Benachrichtigungen

    public let konfiguration: Konfiguration
    /// Invite links opened with the app (FE-15).
    public let links: Einladungslinks

    public struct Konfiguration: Sendable {
        public var server: String
        public var onion: String?
        public var verzeichnis: URL
        /// Platform services (nil in tests / simulator where unavailable).
        public var plattform: Plattformschluessel?
        public var passkeys: Passkeys?
        public var attestierung: Attestierung?
        public var linkspeicher: Linkspeicher?

        public init(server: String, onion: String?, verzeichnis: URL, plattform: Plattformschluessel? = nil,
                    passkeys: Passkeys? = nil, attestierung: Attestierung? = nil, linkspeicher: Linkspeicher? = nil) {
            self.server = server
            self.onion = onion
            self.verzeichnis = verzeichnis
            self.plattform = plattform
            self.passkeys = passkeys
            self.attestierung = attestierung
            self.linkspeicher = linkspeicher
        }

        /// Production: chat.marlonmagdich.de, over Tor to the onion service (setting decides).
        public static func produktion(verzeichnis: URL, plattform: Plattformschluessel?, passkeys: Passkeys?,
                                      attestierung: Attestierung?, linkspeicher: Linkspeicher?) -> Konfiguration {
            Konfiguration(server: Adressen.webseite, onion: Adressen.onion, verzeichnis: verzeichnis,
                          plattform: plattform, passkeys: passkeys, attestierung: attestierung,
                          linkspeicher: linkspeicher)
        }
    }

    public init(konfiguration: Konfiguration, benachrichtigungen: Benachrichtigungen? = nil) {
        self.konfiguration = konfiguration
        links = Einladungslinks(speicher: konfiguration.linkspeicher)
        self.benachrichtigungen = benachrichtigungen ?? Benachrichtigungen()
    }

    /// Opens the core and picks the first screen.
    public func starten() {
        guard klient == nil else { return }
        do {
            try Speicherort.vorbereiten(konfiguration.verzeichnis)
            let k = try Klient.neu(
                server: konfiguration.server, onion: konfiguration.onion,
                verzeichnis: konfiguration.verzeichnis.path,
                plattform: konfiguration.plattform, passkeys: konfiguration.passkeys,
                beobachter: Bruecke(self))
            if let a = konfiguration.attestierung { k.attestierungSetzen(a: a) }
            klient = k
            links.laden()
            tor = k.torStatus()
            phase = k.eingerichtet() ? .gesperrt : .willkommen
            if tor?.phase != .aus { Task { try? await k.torStarten() } }
        } catch {
            phase = .defekt(Fehlertext.von(error))
        }
    }

    public func zu(_ p: Phase) {
        links.pruefen()
        phase = p
    }

    /// The system handed over an invite link: remembered, in any phase. The main screen fills the
    /// contact code in, the registration its invite.
    public func linkErhalten(_ text: String) {
        starten()
        links.annehmen(text)
        if links.konto != nil, klient?.eingerichtet() == true {
            links.kontoVergessen()
            links.hinweis = "Diese Einladung ist für ein neues Konto. Auf diesem Gerät gibt es schon eins."
        }
    }

    #if DEBUG
    /// UI test of the chat list (`Listenprobe`): a fake core instead of `starten`.
    public func probe(_ k: Klient) { klient = k }
    /// UI test of the open chat (`Chatprobe`): the core's events, which the fake core cannot send.
    public func probeTippen(_ gruppe: String) { meldenTippen(gruppe) }
    public func probeChat(_ gruppe: String) { meldenChat(gruppe) }
    #endif

    /// Unlocked before Tor is up (AE-23): the lock screen shows „Entsperrt – Tor wird aufgebaut…“
    /// until `meldenTor` opens the app.
    public private(set) var wartetAufTor = false
    /// Counts locks: each one gets a fresh lock screen with its own biometric prompt.
    public private(set) var sperrStand = 0
    /// Locked by the user („Jetzt sperren“): no prompt right after, that would undo it.
    public private(set) var selbstGesperrt = false

    /// The lock screen opened the store: into the app, or wait for Tor first.
    public func geoeffnet() async {
        if torBereit { await entsperrt() } else { wartetAufTor = true }
    }

    private func sperreZeigen() {
        // No titles or previews stay in memory; a load still running ends in the old list.
        chatliste = klient.map { Chatliste(klient: $0) }
        let oeffnete = oeffnende != nil
        oeffnende = nil
        // Already on the lock screen (event and return to the foreground can both report it).
        if phase == .gesperrt && !wartetAufTor && !oeffnete { return }
        wartetAufTor = false
        tippende = [:]
        sperrStand &+= 1
        phase = .gesperrt
    }

    /// The list of the unlock whose first reads still run.
    private var oeffnende: Chatliste?

    /// After a successful unlock or registration.
    public func entsperrt() async { await entsperrt(chatliste) }

    /// `liste` stands for this unlock: every lock and reset replaces it, then this unlock no longer counts.
    private func entsperrt(_ liste: Chatliste?) async {
        guard let k = klient, let liste, chatliste === liste else { return }
        oeffnende = liste
        wartetAufTor = false
        selbstGesperrt = false
        let e = try? await k.einstellungen()
        // Before anything that fetches: a fetch holds the core's state lock until it is done.
        await liste.laden()
        guard chatliste === liste else { return }
        oeffnende = nil
        links.kontoVergessen()
        let schutz = bildschirmschutz
        // Counted before the phase changes, so the list never shows the old texts for a moment.
        abrufStarten(k) { if let schutz { try? await k.schutzstatusSetzen(bildschirmschutz: schutz) } }
        phase = (e?.einfuehrungOffen ?? false) ? .einfuehrung : .offen
        await pushAnmelden()
    }

    /// What is on screen: who a screenshot concerns (AE-20).
    public let sicht = Sichtbarkeit()
    /// Whether this device's screenshot protection works (set by the app at start and on change).
    public private(set) var bildschirmschutz: Bool?

    /// A screenshot was taken: encrypted notice to the open chat or to every visible list row.
    public func bildschirmfotoGemacht() async {
        guard let k = klient, phase == .offen, let z = sicht.ziel else { return }
        try? await k.bildschirmfotoMelden(gruppen: z.gruppen, beschreibung: z.beschreibung)
    }

    /// Protection state changed (or became known): every chat gets it (peer warning, AE-20).
    public func schutzstatusMelden(_ an: Bool) async {
        guard bildschirmschutz != an else { return }
        bildschirmschutz = an
        guard let k = klient, phase == .offen || phase == .einfuehrung else { return }
        try? await k.schutzstatusSetzen(bildschirmschutz: an)
    }

    /// iOS handed over the APNs device token (BA-23/T05). It is registered with the server
    /// right away when unlocked, otherwise after the next unlock (needs the session).
    public func pushTokenErhalten(_ token: Data) async {
        pushToken = Push.hex(token)
        await pushAnmelden()
    }

    /// Sends the token with the chosen sound to the server (`PUT /api/push`), or removes this
    /// device's subscription when notifications are off. Failures are silent: the server may run
    /// without APNs, the next unlock tries again.
    public func pushAnmelden() async {
        try? await pushUebertragen()
    }

    private func pushUebertragen() async throws {
        guard let k = klient, phase == .offen || phase == .einfuehrung else { return }
        if !benachrichtigungen.an {
            try await k.pushAus()
        } else if let t = pushToken {
            try await k.pushSetzen(art: "apns", ziel: t, ton: benachrichtigungen.ton.rawValue)
        }
    }

    /// Switches notifications on or off and tells the server right away. Returns an error text
    /// on failure (the setting stays; the next unlock tries again).
    public func benachrichtigungenSetzen(an: Bool) async -> String? {
        benachrichtigungen.an = an
        return await pushErneut()
    }

    /// Changes the alert sound and re-registers right away. Returns an error text on failure.
    public func benachrichtigungstonSetzen(_ ton: Benachrichtigungston) async -> String? {
        benachrichtigungen.ton = ton
        return await pushErneut()
    }

    private func pushErneut() async -> String? {
        do {
            try await pushUebertragen()
            return nil
        } catch {
            return Fehlertext.von(error)
        }
    }

    /// A push woke the app (content-free; it only says „Neue Nachricht“): fetch if unlocked.
    /// Whether a notification is due only matters on Android; iOS shows the APNs alert itself.
    public func geweckt() async {
        _ = try? await klient?.geweckt()
    }

    /// Chat last reloaded by a notification tap; the UI test tells the tap from normal updates by it.
    public private(set) var getipptGeladen: String?

    /// The user tapped „Neue Nachricht“ (AE-23): reload the open chat (the core reports it with
    /// `chatGeaendert`), then fetch everything. While locked nothing: unlocking fetches.
    public func mitteilungGetippt() async {
        guard let k = klient, phase == .offen else { return }
        let offen = sicht.offenerChat
        // The message may be in any chat, also when one is open.
        await abrufStarten(k) {
            if let g = offen, (try? await k.chatNeuLaden(gruppe: g)) != nil { self.getipptGeladen = g }
        }.value
    }

    private var abrufe = 0

    /// A full fetch after unlocking or a notification tap runs: the chat list shows it (FE-10).
    public var wirdAbgerufen: Bool { abrufe > 0 }

    /// `zuerst`, then the full fetch; the list is read again before `wirdAbgerufen` ends, also after a failed fetch.
    @discardableResult
    private func abrufStarten(_ k: Klient, zuerst: @escaping @MainActor () async -> Void) -> Task<Void, Never> {
        let liste = chatliste
        abrufe += 1
        return Task {
            defer { abrufe -= 1 }
            await zuerst()
            try? await k.synchronisieren()
            await liste?.laden()
        }
    }

    public func einfuehrungFertig() async {
        if let k = klient, var e = try? await k.einstellungen() {
            e.einfuehrungOffen = false
            try? await k.einstellungenSetzen(e: e)
        }
        phase = .offen
    }

    public func sperren() async {
        selbstGesperrt = true
        await klient?.sperren()
        sperreZeigen()
    }

    /// Scene went to the background (auto-lock timer runs in the core).
    /// The core finishes the outbox for at most `hoechstens` seconds (FE-13).
    public func hintergrund(hoechstens: UInt32) async -> Ausgangsende {
        selbstGesperrt = false
        return await klient?.hintergrund(hoechstensS: hoechstens) ?? .fertig
    }

    /// Another attempt after `.spaeter`, in the background.
    public func ausgangNachholen(hoechstens: UInt32) async -> Ausgangsende {
        await klient?.ausgangNachholen(hoechstensS: hoechstens) ?? .fertig
    }

    /// A message still waits since the app was closed (readable while locked).
    public var nachrichtWartet: Bool { ausgangOffen(verzeichnis: konfiguration.verzeichnis.path) }

    /// Scene active again: lock screen if the auto-lock time passed. On the lock screen the core
    /// only wakes Tor up; its answer is ignored there (an unlock may finish meanwhile).
    public func vordergrund() async {
        let offen = phase == .offen || phase == .einfuehrung || wartetAufTor
        guard let k = klient, offen || phase == .gesperrt else { return }
        if await k.vordergrund(), offen { sperreZeigen() }
    }

    /// Account gone on this device (deleted, emergency/remote wipe): back to the welcome screen.
    public func zurueckgesetzt(hinweis: String?) {
        klient = nil
        links.verwerfen()
        oeffnende = nil
        wartetAufTor = false
        selbstGesperrt = false
        tippende = [:]
        self.hinweis = hinweis
        phase = .start
        starten()
    }

    /// „Passphrase vergessen?“ → delete all data of this device (store, wrappers, device key)
    /// while locked; the account stays on the server and on other devices.
    public func lokalLoeschen() {
        klient = nil
        konfiguration.plattform?.loeschen()
        try? FileManager.default.removeItem(at: konfiguration.verzeichnis)
        zurueckgesetzt(hinweis: "Die Daten auf diesem Gerät sind gelöscht.")
    }

    // Beobachter events (main actor).
    func meldenGesperrt() {
        guard let k = klient else { return }
        if !k.eingerichtet() {
            zurueckgesetzt(hinweis: "Die Daten dieses Geräts wurden gelöscht.")
        } else if oeffnende != nil || (phase != .willkommen && phase != .registrieren && phase != .koppeln) {
            sperreZeigen()
        }
    }

    func meldenKontakte() { kontakteStand &+= 1 }

    func meldenChat(_ gruppe: String) {
        chatStaende[gruppe, default: 0] &+= 1
        chatStand &+= 1
    }

    func meldenTippen(_ gruppe: String) {
        let namen = klient?.tipptGerade(gruppe: gruppe) ?? []
        tippende[gruppe] = namen.isEmpty ? nil : namen
    }

    func meldenTor(_ s: TorStatus) {
        if s.phase == .fehler && tor?.phase != .fehler { torProblemGeschlossen = false }
        tor = s
        if wartetAufTor && torBereit {
            wartetAufTor = false
            let liste = chatliste
            Task { await entsperrt(liste) }
        }
    }

    public func torProblemSchliessen() { torProblemGeschlossen = true }

    /// „Erneut versuchen“: new bootstrap attempt (D-34; never a connection without Tor).
    public func torErneutVersuchen() async {
        guard let k = klient, !torVersuchLaeuft else { return }
        torVersuchLaeuft = true
        torProblemGeschlossen = false
        try? await k.torStarten()
        tor = k.torStatus()
        torVersuchLaeuft = false
    }

}

/// Core callbacks arrive on Rust threads; hop to the main actor.
final class Bruecke: Beobachter, @unchecked Sendable {
    private weak var modell: AppModell?

    @MainActor init(_ m: AppModell) { modell = m }

    func gesperrt() { Task { @MainActor [weak modell] in modell?.meldenGesperrt() } }
    func kontakteGeaendert() { Task { @MainActor [weak modell] in modell?.meldenKontakte() } }
    func chatGeaendert(gruppe: String) { Task { @MainActor [weak modell] in modell?.meldenChat(gruppe) } }
    func torGeaendert(status: TorStatus) { Task { @MainActor [weak modell] in modell?.meldenTor(status) } }
    func tippenGeaendert(gruppe: String) { Task { @MainActor [weak modell] in modell?.meldenTippen(gruppe) } }
}

/// The app's data directory (store, Tor state, wrappers). Excluded from iCloud and computer
/// backups (BA-23/T03): a restored or new iPhone starts without chats; moving to a new phone
/// works only by pairing it with an existing device.
public enum Speicherort {
    public static func vorbereiten(_ verzeichnis: URL) throws {
        try FileManager.default.createDirectory(at: verzeichnis, withIntermediateDirectories: true)
        var url = verzeichnis
        var werte = URLResourceValues()
        werte.isExcludedFromBackup = true
        #if os(iOS)
        // Without the flag the store would land in backups: refuse to start rather than leak.
        try url.setResourceValues(werte)
        #else
        try? url.setResourceValues(werte)
        #endif
    }

    public static let backupText = "Chats und Schlüssel sind von iCloud- und Computer-Backups ausgenommen. Ein aus einem Backup wiederhergestelltes iPhone startet ohne Chats. Auf ein neues Gerät kommst du nur, indem du es unter „Einstellungen → Meine Geräte“ mit einem deiner Geräte koppelst."
}

/// APNs helpers (D-22: the push carries only the fixed text „Neue Nachricht“).
public enum Push {
    /// Device token as lowercase hex, the form the server expects.
    public static func hex(_ token: Data) -> String {
        token.map { String(format: "%02x", $0) }.joined()
    }
}

public enum Adressen {
    /// Onion service of the server (BA-20, docs/konzept.md).
    public static let onion = "zq3t42sqseby7yya6yag4jkbx3w2dbkuvlwfxwslgs6tebhsemizvvad.onion"
    public static let webseite = "https://chat.marlonmagdich.de"
    public static let datenschutz = webseite + "/datenschutz.html"
    public static let impressum = webseite + "/impressum.html"
    /// Terms of use with zero tolerance and the report/block path (BA-23/T12, guideline 1.2).
    public static let nutzungsbedingungen = webseite + "/nutzungsbedingungen"
    /// Support contact from the imprint (App Review guideline 1.2: users can reach the developer).
    public static let support = "mailto:support@wannwosaufen.de?subject=Sicherer%20Chat"
}

/// German user-facing text of any error (core errors carry their own German text).
public enum Fehlertext {
    public static func von(_ e: Error, sonst: String = "Das hat nicht geklappt. Bitte versuche es noch einmal.") -> String {
        guard let k = e as? KlientFehler else { return sonst }
        switch k {
        case let .Server(_, text), let .Netzwerk(text), let .Gesperrt(text), let .Entsperren(text),
             let .Eingabe(text), let .Kopplung(text), let .Intern(text):
            return text.isEmpty ? sonst : text
        }
    }

    /// Server error code (`nicht_gefunden`, `vergeben`, …) if any.
    public static func code(_ e: Error) -> String? {
        if case let .Server(code, _)? = e as? KlientFehler { return code }
        return nil
    }
}
