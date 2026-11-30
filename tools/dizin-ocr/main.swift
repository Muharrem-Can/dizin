// dizin-ocr: Apple Vision ile görselde yazı tanıma yardımcı süreci (macOS). Uzun ömürlü: stdin'den satır satır
// dosya yolu okur, her biri için tek satır JSON yazar. Açılışta küçük bir ısınma isteği yapar (ilk gerçek istek
// 15 sn beklemesin) ve {"ready":true} basar. Metin dışarı çıkmaz; yalnızca çağıran süreç okur.
import Foundation
import Vision
import ImageIO

setvbuf(stdout, nil, _IOLBF, 0)

func emit(_ obj: [String: Any]) {
    if let d = try? JSONSerialization.data(withJSONObject: obj), let s = String(data: d, encoding: .utf8) {
        print(s)
        fflush(stdout)
    }
}

func makeRequest() -> VNRecognizeTextRequest {
    let req = VNRecognizeTextRequest()
    req.recognitionLevel = .accurate
    req.recognitionLanguages = ["tr-TR", "en-US"]
    req.usesLanguageCorrection = true
    return req
}

func recognize(_ path: String) -> [String: Any] {
    let t0 = Date()
    let url = URL(fileURLWithPath: path) as CFURL
    guard let src = CGImageSourceCreateWithURL(url, nil), let cg = CGImageSourceCreateImageAtIndex(src, 0, nil) else {
        return ["ok": false, "error": "görsel açılamadı"]
    }
    // Vision 3 pikselden küçük kenarı reddeder (izleme pikselleri, ayraç GIF'leri): hata değil, yazısız görsel
    if cg.width < 3 || cg.height < 3 {
        return ["ok": true, "text": "", "lines": 0, "ms": 0, "width": cg.width, "height": cg.height]
    }
    // EXIF yönü: telefon fotoğrafları yan kaydedilmiş olabilir; Vision'a bildirilmezse yazı tanınmaz
    var orientation = CGImagePropertyOrientation.up
    if let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any],
       let raw = props[kCGImagePropertyOrientation] as? UInt32, let o = CGImagePropertyOrientation(rawValue: raw) {
        orientation = o
    }
    let req = makeRequest()
    do {
        try VNImageRequestHandler(cgImage: cg, orientation: orientation, options: [:]).perform([req])
    } catch {
        return ["ok": false, "error": "\(error)"]
    }
    let lines = (req.results ?? []).compactMap { $0.topCandidates(1).first?.string }
    return ["ok": true, "text": lines.joined(separator: "\n"), "lines": lines.count,
            "ms": Int(Date().timeIntervalSince(t0) * 1000), "width": cg.width, "height": cg.height]
}

// Isınma
if let ctx = CGContext(data: nil, width: 64, height: 64, bitsPerComponent: 8, bytesPerRow: 0,
                       space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
   let cg = ctx.makeImage() {
    try? VNImageRequestHandler(cgImage: cg, options: [:]).perform([makeRequest()])
}
emit(["ready": true])

while let line = readLine() {
    let p = line.trimmingCharacters(in: .whitespacesAndNewlines)
    if p.isEmpty { continue }
    autoreleasepool { emit(recognize(p)) }
}
