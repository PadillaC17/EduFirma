use anyhow::{Context, Result, ensure};
use lopdf::{Dictionary, Document, Object, ObjectId};
use openssl::{
    pkcs7::{Pkcs7, Pkcs7Flags as Flags},
    stack::Stack,
    x509::store::X509StoreBuilder,
};
use std::collections::HashSet;

pub fn array(doc: &Document, d: &Dictionary, key: &[u8]) -> Result<Vec<Object>> {
    if !d.has(key) {
        return Ok(vec![]);
    }
    Ok(d.get_deref(key, doc)?.as_array()?.clone())
}
pub fn form(doc: &Document) -> Result<Dictionary> {
    let root = doc.catalog()?;
    ensure!(
        !root.has(b"Perms"),
        "Documento certificado o con permisos especiales (DocMDP)."
    );
    if !root.has(b"AcroForm") {
        return Ok(Dictionary::new());
    }
    let f = root.get_deref(b"AcroForm", doc)?.as_dict()?;
    ensure!(
        !f.has(b"XFA") && !matches!(f.get(b"NeedAppearances"), Ok(Object::Boolean(true))),
        "Formulario dinámico no admitido"
    );
    Ok(f.clone())
}

#[derive(Debug, PartialEq)]
pub struct Signature {
    field: ObjectId,
    name: Vec<u8>,
    value: ObjectId,
    end: usize,
    digest: [u8; 32],
    pub signer: String,
}

fn check_value(s: &Dictionary, raw: &[u8]) -> Result<(usize, [u8; 32], String)> {
    ensure!(
        !s.has(b"Reference"),
        "Firma con restricciones de cambios. No se puede añadir otra."
    );
    ensure!(
        matches!(
            s.get(b"SubFilter")?.as_name()?,
            b"adbe.pkcs7.detached" | b"ETSI.CAdES.detached"
        ),
        "Formato de firma incompatible"
    );
    let r = s.get(b"ByteRange")?.as_array()?;
    ensure!(r.len() == 4 && r[0].as_i64()? == 0, "ByteRange ambiguo");
    let a = usize::try_from(r[1].as_i64()?)?;
    let b = usize::try_from(r[2].as_i64()?)?;
    let end = b
        .checked_add(usize::try_from(r[3].as_i64()?)?)
        .context("Longitud inválida")?;
    ensure!(
        a > 0
            && b > a
            && end > b
            && end <= raw.len()
            && raw[..end].trim_ascii_end().ends_with(b"%%EOF"),
        "Revisión incompleta"
    );
    let gap = &raw[a..b];
    let der = s.get(b"Contents")?.as_str()?;
    ensure!(
        gap.starts_with(b"<")
            && gap.ends_with(b">")
            && gap.len() > 2
            && hex::decode(&gap[1..gap.len() - 1])? == der
            && raw[..a].trim_ascii_end().ends_with(b"/Contents"),
        "El rango excluido no coincide con la firma"
    );
    let p = Pkcs7::from_der(der)?;
    let encoded = p.to_der()?;
    ensure!(
        der.starts_with(&encoded) && der[encoded.len()..].iter().all(|v| *v == 0),
        "Contenido CMS ambiguo"
    );
    let certs = Stack::new()?;
    let signers = p.signers(&certs, Flags::empty())?;
    ensure!(signers.len() == 1, "Se esperaba un firmante por campo");
    let data = [&raw[..a], &raw[b..end]].concat();
    let store = X509StoreBuilder::new()?.build();
    p.verify(
        &certs,
        &store,
        Some(&data),
        None,
        Flags::BINARY | Flags::NOVERIFY | Flags::NO_DUAL_CONTENT,
    )
    .context("Firma inválida o documento alterado")?;
    Ok((
        end,
        openssl::sha::sha256(der),
        crate::common_name(&signers[0])?,
    ))
}

pub fn inspect(doc: &Document, raw: &[u8]) -> Result<Vec<Signature>> {
    ensure!(
        !doc.is_encrypted() && doc.encryption_state.is_none(),
        "PDF cifrado"
    );
    let mut pending = array(doc, &form(doc)?, b"Fields")?;
    let mut visited = HashSet::new();
    let mut names = HashSet::new();
    let mut values = HashSet::new();
    let mut signatures = vec![];
    while let Some(obj) = pending.pop() {
        let field = obj.as_reference().context("Campo directo no admitido")?;
        ensure!(visited.insert(field), "Campo duplicado o circular");
        let d = doc.get_dictionary(field)?;
        ensure!(!d.has(b"Lock"), "Hay campos con bloqueo de firma");
        pending.extend(array(doc, d, b"Kids")?);
        if !matches!(d.get(b"FT"),Ok(Object::Name(n)) if n==b"Sig") {
            continue;
        }
        let name = d.get(b"T")?.as_str()?.to_vec();
        ensure!(names.insert(name.clone()), "Nombres de firma duplicados");
        if !d.has(b"V") || matches!(d.get(b"V"), Ok(Object::Null)) {
            continue;
        }
        let value = d.get(b"V")?.as_reference()?;
        ensure!(values.insert(value), "Firma compartida entre varios campos");
        let (end, digest, signer) = check_value(doc.get_dictionary(value)?, raw)?;
        signatures.push(Signature {
            field,
            name,
            value,
            end,
            digest,
            signer,
        });
    }
    for (id, obj) in &doc.objects {
        if let Ok(d) = obj.as_dict() {
            if d.has(b"ByteRange")
                || matches!(d.get(b"Type"),Ok(Object::Name(n)) if n==b"Sig"||n==b"DocTimeStamp")
            {
                ensure!(values.contains(id), "Firma sin campo reconocido");
            }
        }
    }
    signatures.sort_by_key(|s| s.end);
    ensure!(
        signatures.windows(2).all(|w| w[0].end < w[1].end),
        "Revisiones ambiguas"
    );
    if let Some(last) = signatures.last() {
        ensure!(
            raw[last.end..].trim_ascii().is_empty(),
            "Hay cambios posteriores a la última firma"
        );
    } else {
        ensure!(
            !raw.windows(10).any(|v| v == b"/ByteRange"),
            "Posible firma no reconocida"
        );
    }
    Ok(signatures)
}
