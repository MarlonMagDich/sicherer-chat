import AVFoundation
import ChatLogik
import Klient
import SwiftUI

/// Voice recording (R-36): AAC in MP4, mono, max 5 minutes. The recording lives in the app's
/// temporary folder (file protection complete) only until it is sent or cancelled.
@Observable
final class Sprachaufnahme: NSObject, AVAudioRecorderDelegate {
    private(set) var laeuft = false
    private(set) var sekunden = 0
    private(set) var fehler: String?
    /// Reached 5 minutes: stopped automatically, waiting for „Senden“ or „Abbrechen“.
    private(set) var amEnde = false

    private var recorder: AVAudioRecorder?
    private var datei: URL?
    private var uhr: Task<Void, Never>?

    /// Asks for the microphone if needed and starts recording; false if not allowed.
    @MainActor
    func starten() async -> Bool {
        fehler = nil
        guard await AVAudioApplication.requestRecordPermission() else {
            fehler = "Ohne Mikrofonzugriff kann keine Sprachnachricht aufgenommen werden. Du kannst ihn in den Einstellungen erlauben."
            return false
        }
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("sprache-\(UUID().uuidString).m4a")
        let einstellungen: [String: Any] = [
            AVFormatIDKey: Int(kAudioFormatMPEG4AAC),
            AVSampleRateKey: 22_050,
            AVNumberOfChannelsKey: 1,
            AVEncoderBitRateKey: 32_000,
            AVEncoderAudioQualityKey: AVAudioQuality.medium.rawValue,
        ]
        do {
            let sitzung = AVAudioSession.sharedInstance()
            try sitzung.setCategory(.playAndRecord, mode: .spokenAudio, options: [.defaultToSpeaker, .allowBluetooth])
            try sitzung.setActive(true)
            FileManager.default.createFile(atPath: url.path, contents: nil,
                                           attributes: [.protectionKey: FileProtectionType.complete])
            let r = try AVAudioRecorder(url: url, settings: einstellungen)
            r.delegate = self
            guard r.record(forDuration: TimeInterval(Texte.maxSprache)) else { throw CocoaError(.fileWriteUnknown) }
            recorder = r
            datei = url
            sekunden = 0
            amEnde = false
            laeuft = true
            uhr = Task { @MainActor [weak self] in
                while let self, self.laeuft, !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(250))
                    if let r = self.recorder, r.isRecording { self.sekunden = min(Int(r.currentTime), Texte.maxSprache) }
                }
            }
            return true
        } catch {
            Self.wegwerfen(url)
            fehler = "Die Aufnahme konnte nicht gestartet werden."
            return false
        }
    }

    /// Stops and returns the recording (the file is deleted right away).
    @MainActor
    func beenden() -> (daten: Data, sekunden: Int)? {
        let dauer = recorder.map { $0.isRecording ? $0.currentTime : TimeInterval(sekunden) } ?? 0
        recorder?.stop()
        let url = datei
        aufraeumen()
        guard let url else { return nil }
        defer { Self.wegwerfen(url) }
        guard let daten = try? Data(contentsOf: url), !daten.isEmpty else { return nil }
        return (daten, max(1, min(Int(dauer.rounded(.up)), Texte.maxSprache)))
    }

    /// Cancels and deletes the recording.
    @MainActor
    func abbrechen() {
        recorder?.stop()
        recorder?.deleteRecording()
        let url = datei
        aufraeumen()
        if let url { Self.wegwerfen(url) }
    }

    private func aufraeumen() {
        uhr?.cancel()
        uhr = nil
        recorder = nil
        datei = nil
        laeuft = false
        amEnde = false
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    func audioRecorderDidFinishRecording(_ recorder: AVAudioRecorder, successfully flag: Bool) {
        // Time limit reached (5 min): keep the file for „Senden“.
        Task { @MainActor in
            guard self.laeuft else { return }
            self.sekunden = Texte.maxSprache
            self.amEnde = true
        }
    }

    /// Deletes a temporary recording; leftovers of an earlier run go too.
    static func wegwerfen(_ url: URL) {
        try? FileManager.default.removeItem(at: url)
    }

    /// Removes leftover recordings (e.g. after the app was killed while recording).
    static func resteEntfernen() {
        let tmp = FileManager.default.temporaryDirectory
        let namen = (try? FileManager.default.contentsOfDirectory(atPath: tmp.path)) ?? []
        for n in namen where n.hasPrefix("sprache-") && n.hasSuffix(".m4a") {
            wegwerfen(tmp.appendingPathComponent(n))
        }
    }
}

/// Composer bar while recording: red dot, elapsed and remaining time, cancel and send.
struct AufnahmeLeiste: View {
    let aufnahme: Sprachaufnahme
    let modell: ChatModell

    var body: some View {
        HStack(spacing: Tokens.Abstand.s) {
            Button { aufnahme.abbrechen() } label: {
                Image(systemName: "trash").frame(width: Tokens.tippflaeche, height: Tokens.tippflaeche)
            }
            .foregroundStyle(Color.gefahr)
            .accessibilityLabel("Aufnahme verwerfen")
            .accessibilityIdentifier("aufnahme-abbrechen")
            Circle().fill(aufnahme.amEnde ? Color.leise : Color.gefahr).frame(width: 10, height: 10)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(Texte.aufnahme(aufnahme.sekunden)).monospacedDigit()
                    .accessibilityIdentifier("aufnahme-zeit")
                if aufnahme.amEnde {
                    Text("Höchstens 5 Minuten – Aufnahme beendet.").font(.caption).foregroundStyle(Color.leise)
                } else if modell.einmal {
                    Text("Wird als Einmal-Nachricht gesendet").font(.caption).foregroundStyle(Color.leise)
                }
            }
            Spacer()
            Button {
                guard let a = aufnahme.beenden() else { return }
                Task { await modell.spracheSenden(a.daten, sekunden: a.sekunden) }
            } label: {
                Image(systemName: "arrow.up.circle.fill").font(.title)
                    .frame(width: Tokens.tippflaeche, height: Tokens.tippflaeche)
            }
            .foregroundStyle(Color.akzent)
            .accessibilityLabel("Sprachnachricht senden")
            .accessibilityIdentifier("aufnahme-senden")
        }
        .accessibilityElement(children: .contain)
    }
}

/// In-memory player for one voice message (no temporary file).
@Observable
final class Sprachwiedergabe: NSObject, AVAudioPlayerDelegate {
    private(set) var spielt = false
    private(set) var position: TimeInterval = 0
    private(set) var dauer: TimeInterval = 0
    private var player: AVAudioPlayer?
    private var uhr: Task<Void, Never>?
    /// Called once playback reached the end (one-time voice messages close then).
    var amEnde: (() -> Void)?

    @MainActor
    func umschalten(_ daten: Data) {
        if spielt {
            player?.pause()
            spielt = false
            return
        }
        do {
            if player == nil {
                try AVAudioSession.sharedInstance().setCategory(.playback, mode: .spokenAudio)
                let p = try AVAudioPlayer(data: daten)
                p.delegate = self
                dauer = p.duration
                player = p
            }
            try AVAudioSession.sharedInstance().setActive(true)
            player?.play()
            spielt = true
            uhr?.cancel()
            uhr = Task { @MainActor [weak self] in
                while let self, self.spielt, !Task.isCancelled {
                    self.position = self.player?.currentTime ?? 0
                    try? await Task.sleep(for: .milliseconds(200))
                }
            }
        } catch {
            spielt = false
        }
    }

    @MainActor
    func stoppen() {
        player?.stop()
        player = nil
        spielt = false
        uhr?.cancel()
    }

    func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        Task { @MainActor in
            self.spielt = false
            self.position = 0
            self.player?.currentTime = 0
            self.amEnde?()
        }
    }
}

/// Play button, progress and length.
struct SprachSpieler: View {
    let daten: Data?
    let sekunden: Int
    var laedt = false
    /// Button and progress colour (own bubbles are accent-coloured).
    var farbe: Color = .akzent
    var amEnde: (() -> Void)?
    var laden: (() async -> Data?)?
    @State private var wiedergabe = Sprachwiedergabe()
    @State private var geladen: Data?
    @State private var holt = false

    var body: some View {
        HStack(spacing: Tokens.Abstand.s) {
            Button {
                Task {
                    var d = daten ?? geladen
                    if d == nil, let laden {
                        holt = true
                        d = await laden()
                        geladen = d
                        holt = false
                    }
                    if let d { wiedergabe.umschalten(d) }
                }
            } label: {
                Group {
                    if holt || laedt { ProgressView() } else {
                        Image(systemName: wiedergabe.spielt ? "pause.circle.fill" : "play.circle.fill").font(.title)
                    }
                }
                .frame(width: Tokens.tippflaeche, height: Tokens.tippflaeche)
            }
            .foregroundStyle(farbe)
            .accessibilityLabel(wiedergabe.spielt ? "Pause" : "Sprachnachricht abspielen")
            .accessibilityIdentifier("sprache-abspielen")
            ProgressView(value: wiedergabe.dauer > 0 ? min(wiedergabe.position / wiedergabe.dauer, 1) : 0)
                .frame(minWidth: 80)
                .tint(farbe)
                .accessibilityHidden(true)
            Text(Texte.dauer(wiedergabe.spielt ? Int(wiedergabe.position) : sekunden)).monospacedDigit().font(.footnote)
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Sprachnachricht, \(Texte.dauer(sekunden))")
        .onAppear { wiedergabe.amEnde = amEnde }
        .onDisappear { wiedergabe.stoppen() }
    }
}

/// Voice message in a chat bubble: loads the decrypted audio into memory on first play.
struct SprachAnhang: View {
    let n: NachrichtAnsicht
    let sekunden: Int
    let modell: ChatModell
    @State private var fehler: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            SprachSpieler(daten: nil, sekunden: sekunden, farbe: n.eigen ? .knopfText : .akzent, laden: {
                do {
                    return try await modell.dateiLaden(n)
                } catch {
                    fehler = Fehlertext.von(error, sonst: "Die Sprachnachricht konnte nicht geladen werden.")
                    return nil
                }
            })
            Fehlerzeile(text: fehler)
        }
        .frame(minWidth: 220)
    }
}
