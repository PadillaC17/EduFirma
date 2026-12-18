#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod gui;
mod stamp;
mod verify;
use anyhow::{Context, Result, bail, ensure};
use lopdf::{Document, IncrementalDocument, Object, ObjectId, StringFormat, dictionary};
use openssl::{
    asn1::Asn1Time,
    nid::Nid,
    pkcs7::{Pkcs7, Pkcs7Flags},
    pkcs12::{ParsedPkcs12_2, Pkcs12},
    stack::Stack,
    x509::X509Ref,
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use verify::{array, form, inspect};

fn common_name(c: &X509Ref) -> Result<String> {
    Ok(c.subject_name()
        .entries_by_nid(Nid::COMMONNAME)
        .next()
        .context("Certificado sin nombre común")?
        .data()
        .to_string()?)
}
fn load_cert(path: &Path, pass: &str) -> Result<ParsedPkcs12_2> {
    ensure!(!pass.contains('\0'), "Contraseña inválida");
    let identity = Pkcs12::from_der(&fs::read(path)?)?
        .parse2(pass)
        .context("Contraseña incorrecta o P12 incompatible")?;
    let c = identity.cert.as_ref().context("Falta el certificado")?;
    let key = identity.pkey.as_ref().context("Falta la clave privada")?;
    ensure!(
        key.public_eq(&*c.public_key()?),
        "La clave no corresponde al certificado"
    );
    Ok(identity)
}
fn bounds(doc: &Document, id: ObjectId) -> Result<[f32; 4]> {
    let mut d = doc.get_dictionary(id)?;
    let mut crop = None;
    let mut media = None;
    let mut rotation = None;
    for _ in 0..64 {
        for (k, v) in [
            (b"CropBox".as_slice(), &mut crop),
            (b"MediaBox", &mut media),
        ] {
            if v.is_none() && d.has(k) {
                let a = d.get_deref(k, doc)?.as_array()?;
                ensure!(a.len() == 4, "Página inválida");
                *v = Some([
                    a[0].as_float()?,
                    a[1].as_float()?,
                    a[2].as_float()?,
                    a[3].as_float()?,
                ]);
            }
        }
        if rotation.is_none() && d.has(b"Rotate") {
            rotation = Some(d.get_deref(b"Rotate", doc)?.as_i64()?);
        }
        if !d.has(b"Parent") {
            break;
        }
        d = d.get_deref(b"Parent", doc)?.as_dict()?;
    }
    ensure!(
        rotation.unwrap_or(0) % 360 == 0,
        "Página rotada no admitida"
    );
    let [l, b, r, t] = media.context("Falta MediaBox")?;
    let [x, y, u, v] = crop.unwrap_or([l, b, r, t]);
    Ok([l.max(x), b.max(y), r.min(u), t.min(v)])
}

fn sign(raw: Vec<u8>, identity: &ParsedPkcs12_2, page: u32, x: f32, y: f32) -> Result<Vec<u8>> {
    let cert = identity.cert.as_ref().context("Falta el certificado")?;
    let now = Asn1Time::days_from_now(0)?;
    ensure!(
        cert.not_before() <= now && cert.not_after() >= now,
        "Certificado fuera de vigencia"
    );
    let name = common_name(cert)?;
    let time = chrono::Local::now();
    let doc = Document::load_mem(&raw)?;
    let old = inspect(&doc, &raw)?;
    let root = doc.trailer.get(b"Root")?.as_reference()?;
    let mut catalog = doc.catalog()?.clone();
    let mut acro = form(&doc)?;
    let mut fields = array(&doc, &acro, b"Fields")?;
    let pid = *doc.get_pages().get(&page).context("Página inexistente")?;
    let mut pg = doc.get_dictionary(pid)?.clone();
    let mut annots = array(&doc, &pg, b"Annots")?;
    let [l, b, r, t] = bounds(&doc, pid)?;
    ensure!(
        x >= l && y >= b && x + 205. <= r && y + 56. <= t,
        "El sello se sale de la página"
    );
    for a in &annots {
        let obj = doc.dereference(a)?.1.as_dict()?;
        if let Ok(rect) = obj.get_deref(b"Rect", &doc) {
            let v = rect.as_array()?;
            ensure!(v.len() == 4, "Anotación inválida");
            let (x1, y1, x2, y2) = (
                v[0].as_float()?,
                v[1].as_float()?,
                v[2].as_float()?,
                v[3].as_float()?,
            );
            ensure!(
                x >= x1.max(x2)
                    || x + 205. <= x1.min(x2)
                    || y >= y1.max(y2)
                    || y + 56. <= y1.min(y2),
                "Hay una firma o anotación en ese lugar. Elige otro espacio."
            );
        }
    }
    let offset = raw.len();
    let mut inc = IncrementalDocument::create_from(raw, doc);
    let next = &mut inc.new_document;
    let ap = stamp::make(next, &name, &time)?;
    const CAP: usize = 32768;
    let sig=next.add_object(dictionary!{"Type"=>"Sig","Filter"=>"Adobe.PPKLite","SubFilter"=>"adbe.pkcs7.detached","M"=>Object::string_literal(time.format("D:%Y%m%d%H%M%S%:z").to_string().replace(':',"'").replacen("D'","D:",1)+"'"),"ByteRange"=>vec![0.into(),99999999991i64.into(),99999999992i64.into(),99999999993i64.into()],"Contents"=>Object::String(vec![0;CAP],StringFormat::Hexadecimal)});
    let field=next.add_object(dictionary!{"Type"=>"Annot","Subtype"=>"Widget","FT"=>"Sig","T"=>Object::string_literal(format!("EduFirma_{}_{}",sig.0,offset)),"F"=>4,"Rect"=>vec![x.into(),y.into(),(x+205.).into(),(y+56.).into()],"P"=>pid,"V"=>sig,"AP"=>dictionary!{"N"=>ap}});
    fields.push(field.into());
    annots.push(field.into());
    acro.set("Fields", fields);
    acro.set("SigFlags", 3);
    if let Ok(id) = catalog.get(b"AcroForm").and_then(Object::as_reference) {
        next.set_object(id, acro)
    } else {
        catalog.set("AcroForm", next.add_object(acro));
        next.set_object(root, catalog)
    }
    pg.set("Annots", annots);
    next.set_object(pid, pg);
    let mut out = vec![];
    inc.save_to(&mut out)?;
    ensure!(
        out.starts_with(inc.get_prev_documents_bytes()),
        "Los bytes originales cambiaron"
    );
    let marker = b"99999999991 99999999992 99999999993";
    let idx = offset
        + out[offset..]
            .windows(marker.len())
            .position(|s| s == marker)
            .context("No se pudo ubicar ByteRange")?;
    let start = idx
        + out[idx..]
            .iter()
            .position(|v| *v == b'<')
            .context("Falta Contents")?;
    let end = start + 2 * CAP + 2;
    ensure!(
        end < out.len() && out[end - 1] == b'>',
        "Reserva de firma inválida"
    );
    let range = format!("{start:011} {end:011} {:011}", out.len() - end);
    out[idx..idx + marker.len()].copy_from_slice(range.as_bytes());
    let data = [&out[..start], &out[end..]].concat();
    let empty = Stack::new()?;
    let cms = Pkcs7::sign(
        cert,
        identity.pkey.as_ref().context("Sin clave")?,
        identity.ca.as_ref().unwrap_or(&empty),
        &data,
        Pkcs7Flags::DETACHED | Pkcs7Flags::BINARY,
    )?
    .to_der()?;
    ensure!(cms.len() <= CAP, "Firma demasiado grande");
    hex::encode_to_slice(&cms, &mut out[start + 1..start + 1 + 2 * cms.len()])?;
    let after = inspect(&Document::load_mem(&out)?, &out)?;
    ensure!(
        after.len() == old.len() + 1 && after.starts_with(&old),
        "No se conservaron las firmas"
    );
    Ok(out)
}
fn save(path: &Path, data: &[u8]) -> Result<PathBuf> {
    let folder = path.parent().context("Ruta inválida")?;
    let stem = path
        .file_stem()
        .context("Nombre inválido")?
        .to_string_lossy();
    let mut tmp = tempfile::NamedTempFile::new_in(folder)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    for i in 1..10000 {
        let suffix = if i == 1 {
            String::new()
        } else {
            format!("_{i}")
        };
        let dest = folder.join(format!("{stem}_EduFirma{suffix}.pdf"));
        match tmp.persist_noclobber(&dest) {
            Ok(_) => return Ok(dest),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => tmp = e.file,
            Err(e) => return Err(e.error.into()),
        }
    }
    bail!("No hay nombre disponible")
}
#[cfg(windows)]
fn main() -> eframe::Result {
    gui::run()
}
#[cfg(not(windows))]
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let path = Path::new(
        args.get(1)
            .context("edufirma archivo.pdf [cert.p12 página x y]")?,
    );
    let raw = fs::read(path)?;
    if args.len() == 2 {
        for s in inspect(&Document::load_mem(&raw)?, &raw)? {
            println!("{}", s.signer)
        }
        return Ok(());
    }
    ensure!(args.len() == 6, "Se requiere certificado, página, x, y");
    let mut pass = zeroize::Zeroizing::new(String::new());
    std::io::stdin().read_line(&mut pass)?;
    let id = load_cert(Path::new(&args[2]), pass.trim_end_matches(['\r', '\n']))?;
    drop(pass);
    let data = sign(
        raw,
        &id,
        args[3].parse()?,
        args[4].parse()?,
        args[5].parse()?,
    )?;
    println!("{}", save(path, &data)?.display());
    Ok(())
}
