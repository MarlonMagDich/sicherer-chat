import Foundation

print("version=\(kernVersion())")
let v = passphraseErzeugen()
print("woerter=\(v.woerter.count) staerke=\(passphraseStaerke(passphrase: v.text).stufe)")
print("bereit=\(await bereit())")
let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString).path
try FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
let k = try Klient.neu(server: "http://127.0.0.1:9", onion: nil, verzeichnis: dir, plattform: nil, passkeys: nil, beobachter: nil)
print("eingerichtet=\(k.eingerichtet())")
do { _ = try await k.benutzername() } catch KlientFehler.Gesperrt(let text) { print("fehler=\(text)") }
