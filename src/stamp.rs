use anyhow::Result;
use lopdf::{Document, ObjectId, Stream, dictionary};
use qrcode::{Color, QrCode};
use std::fmt::Write;

pub fn make(
    doc: &mut Document,
    name: &str,
    now: &chrono::DateTime<chrono::Local>,
) -> Result<ObjectId> {
    let image=doc.add_object(Stream::new(dictionary!{"Type"=>"XObject","Subtype"=>"Image","Width"=>520,"Height"=>432,"ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8,"Filter"=>"DCTDecode"},include_bytes!("../EduFirma/Assets/MarcaEduVirtual.jpg").to_vec()));
    let font=doc.add_object(dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica-Bold","Encoding"=>"WinAnsiEncoding"});
    let mut content = String::from(
        "q 59 0 0 49 145 3 cm /Logo Do Q\n0.08 0.6 0.8 RG 1 24 m 87 24 l S\n0.03 0.13 0.3 rg\n",
    );
    let words: Vec<_> = name.split_whitespace().collect();
    let split = if name.chars().count() > 18 {
        words.len().div_ceil(2)
    } else {
        words.len()
    };
    for (y, line) in [
        (43, words[..split].join(" ")),
        (32, words[split..].join(" ")),
        (14, "Firmado electrónicamente".into()),
        (5, now.format("%d/%m/%Y %H:%M:%S").to_string()),
    ] {
        let bytes: Vec<u8> = line
            .chars()
            .map(|c| u8::try_from(c as u32).unwrap_or(b'?'))
            .collect();
        let size = (if y > 20 { 7.5f32 } else { 5.8 }).min(87. / bytes.len().max(1) as f32);
        writeln!(
            content,
            "BT /F {size:.2} Tf 1 {y} Td <{}> Tj ET",
            hex::encode(bytes)
        )?;
    }
    let qr = QrCode::new(format!(
        "EduVirtual Firmas\nFirmado por {name}\n{}\nVerificar firma en el PDF",
        now.to_rfc3339()
    ))?;
    let n = qr.width();
    let step = 51. / (n + 8) as f32;
    writeln!(
        content,
        "1 g 91 2 51 51 re f 0 g q {step:.5} 0 0 {step:.5} 91 2 cm"
    )?;
    for y in 0..n {
        for x in 0..n {
            if qr[(x, y)] == Color::Dark {
                writeln!(content, "{} {} 1.01 1.01 re", x + 4, n + 3 - y)?;
            }
        }
    }
    content.push_str("f Q");
    let mut stream = Stream::new(
        dictionary! {"Type"=>"XObject","Subtype"=>"Form","BBox"=>vec![0.into(),0.into(),205.into(),56.into()],"Resources"=>dictionary!{"XObject"=>dictionary!{"Logo"=>image},"Font"=>dictionary!{"F"=>font}}},
        content.into_bytes(),
    );
    stream.compress()?;
    Ok(doc.add_object(stream))
}
