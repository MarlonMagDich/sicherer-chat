import ChatLogik
import AVFoundation
import CoreImage
import CoreImage.CIFilterBuiltins
import PhotosUI
import SwiftUI
import UIKit

/// Where a QR text came from: only a live camera scan proves you face each other.
enum QrQuelle { case kamera, foto }

/// QR input from the rear camera or a chosen photo (port of teile/QrScanner.svelte).
/// `gelesen` returns true to stop the camera.
struct QrScanner: View {
    var gelesen: (String, QrQuelle) -> Bool
    @State private var laeuft = false
    @State private var fehler: String?
    @State private var foto: PhotosPickerItem?
    /// Camera permission denied: offer the way into the system settings.
    @State private var gesperrt = false

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Abstand.s) {
            if laeuft {
                KameraVorschau { text in
                    if gelesen(text, .kamera) { laeuft = false }
                } fehlgeschlagen: {
                    laeuft = false
                    gesperrt = AVCaptureDevice.authorizationStatus(for: .video) == .denied
                    fehler = gesperrt
                        ? "Ohne Kamerazugriff kannst du ein Foto des QR-Codes wählen. Den Zugriff kannst du in den iPhone-Einstellungen erlauben."
                        : "Die Kamera ließ sich nicht öffnen. Du kannst stattdessen ein Foto des QR-Codes wählen."
                }
                .aspectRatio(1, contentMode: .fit)
                .clipShape(RoundedRectangle(cornerRadius: Tokens.radius))
                .accessibilityLabel("Kamerabild")
            }
            if KameraVorschau.verfuegbar {
                Button(laeuft ? "Kamera stoppen" : "QR-Code scannen") {
                    fehler = nil
                    gesperrt = false
                    laeuft.toggle()
                }
                .buttonStyle(.zweit)
                .accessibilityIdentifier("qr-scannen")
            }
            PhotosPicker("QR-Code aus Foto lesen", selection: $foto, matching: .images)
                .buttonStyle(.zweit)
                .accessibilityIdentifier("qr-foto")
            Fehlerzeile(text: fehler)
            if gesperrt {
                Button("iPhone-Einstellungen öffnen") {
                    if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                }
                .buttonStyle(.zweit)
                .accessibilityIdentifier("kamera-einstellungen")
            }
        }
        .onChange(of: foto) { _, neu in
            guard let neu else { return }
            Task {
                fehler = nil
                let daten = try? await neu.loadTransferable(type: Data.self)
                foto = nil
                guard let daten, let text = QrBild.lesen(daten) else {
                    fehler = "Auf dem Bild wurde kein QR-Code erkannt."
                    return
                }
                _ = gelesen(text, .foto)
            }
        }
        .onDisappear { laeuft = false }
    }
}

enum QrBild {
    /// First QR code in an image.
    static func lesen(_ daten: Data) -> String? {
        guard let bild = CIImage(data: daten) else { return nil }
        let erkenner = CIDetector(ofType: CIDetectorTypeQRCode, context: nil,
                                  options: [CIDetectorAccuracy: CIDetectorAccuracyHigh])
        return erkenner?.features(in: bild).compactMap { ($0 as? CIQRCodeFeature)?.messageString }.first
    }

    /// QR code, level M, quiet zone 4, black on white (teile/QrCode.svelte).
    static func erzeugen(_ text: String) -> UIImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(text.utf8)
        filter.correctionLevel = "M"
        guard let roh = filter.outputImage else { return nil }
        // CoreImage adds no quiet zone: pad 4 modules of white.
        let rand = roh.extent.insetBy(dx: -4, dy: -4)
        let weiss = CIImage(color: .white).cropped(to: rand)
        let mitRand = roh.composited(over: weiss)
        let gross = mitRand.transformed(by: CGAffineTransform(scaleX: 10, y: 10))
        guard let cg = CIContext().createCGImage(gross, from: gross.extent) else { return nil }
        return UIImage(cgImage: cg)
    }
}

/// QR code image with its accessibility label.
struct QrCodeBild: View {
    let text: String
    let beschriftung: String

    var body: some View {
        if let bild = QrBild.erzeugen(text) {
            Image(uiImage: bild)
                .interpolation(.none).resizable().scaledToFit()
                .frame(maxWidth: 260)
                .accessibilityLabel(beschriftung)
                .accessibilityIdentifier("qr")
        }
    }
}

/// Live camera preview that reports QR codes.
struct KameraVorschau: UIViewRepresentable {
    var gefunden: (String) -> Void
    var fehlgeschlagen: () -> Void

    static var verfuegbar: Bool { AVCaptureDevice.default(for: .video) != nil }

    func makeCoordinator() -> Steuerung { Steuerung(gefunden: gefunden, fehlgeschlagen: fehlgeschlagen) }

    func makeUIView(context: Context) -> Vorschau {
        let v = Vorschau()
        context.coordinator.starten(in: v)
        return v
    }

    func updateUIView(_ uiView: Vorschau, context: Context) {}

    static func dismantleUIView(_ uiView: Vorschau, coordinator: Steuerung) { coordinator.stoppen() }

    final class Vorschau: UIView {
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
        var ebene: AVCaptureVideoPreviewLayer { layer as! AVCaptureVideoPreviewLayer }
    }

    final class Steuerung: NSObject, AVCaptureMetadataOutputObjectsDelegate {
        private let sitzung = AVCaptureSession()
        private let gefunden: (String) -> Void
        private let fehlgeschlagen: () -> Void
        private var zuletzt: String?

        init(gefunden: @escaping (String) -> Void, fehlgeschlagen: @escaping () -> Void) {
            self.gefunden = gefunden
            self.fehlgeschlagen = fehlgeschlagen
        }

        func starten(in v: Vorschau) {
            AVCaptureDevice.requestAccess(for: .video) { erlaubt in
                DispatchQueue.main.async {
                    guard erlaubt, let geraet = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: .back),
                          let eingang = try? AVCaptureDeviceInput(device: geraet),
                          self.sitzung.canAddInput(eingang) else {
                        self.fehlgeschlagen()
                        return
                    }
                    self.sitzung.addInput(eingang)
                    let ausgang = AVCaptureMetadataOutput()
                    guard self.sitzung.canAddOutput(ausgang) else {
                        self.fehlgeschlagen()
                        return
                    }
                    self.sitzung.addOutput(ausgang)
                    ausgang.setMetadataObjectsDelegate(self, queue: .main)
                    ausgang.metadataObjectTypes = [.qr]
                    v.ebene.session = self.sitzung
                    v.ebene.videoGravity = .resizeAspectFill
                    DispatchQueue.global(qos: .userInitiated).async { self.sitzung.startRunning() }
                }
            }
        }

        func stoppen() {
            DispatchQueue.global(qos: .userInitiated).async { self.sitzung.stopRunning() }
        }

        func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput objekte: [AVMetadataObject],
                            from connection: AVCaptureConnection) {
            guard let text = objekte.compactMap({ ($0 as? AVMetadataMachineReadableCodeObject)?.stringValue }).first,
                  text != zuletzt else { return }
            zuletzt = text
            gefunden(text)
        }
    }
}
