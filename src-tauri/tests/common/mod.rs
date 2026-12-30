use miniz_oxide::deflate::compress_to_vec;

/// Builds a zip of `(name, data, deflate)` entries in that order.
pub fn zip_parts(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for &(name, data, packed) in entries {
        let body = if packed { compress_to_vec(data, 6) } else { data.to_vec() };
        let method: u16 = if packed { 8 } else { 0 };
        let offset = out.len() as u32;
        out.extend([b"PK\x03\x04".as_slice(), &20u16.to_le_bytes(), &0u16.to_le_bytes(), &method.to_le_bytes(), &[0; 8]].concat());
        out.extend([&(body.len() as u32).to_le_bytes()[..], &(data.len() as u32).to_le_bytes(), &(name.len() as u16).to_le_bytes(), &0u16.to_le_bytes()].concat());
        out.extend(name.as_bytes());
        out.extend(&body);
        central.extend([b"PK\x01\x02".as_slice(), &20u16.to_le_bytes(), &20u16.to_le_bytes(), &0u16.to_le_bytes(), &method.to_le_bytes(), &[0; 8]].concat());
        central.extend([&(body.len() as u32).to_le_bytes()[..], &(data.len() as u32).to_le_bytes(), &(name.len() as u16).to_le_bytes(), &[0; 12], &offset.to_le_bytes()].concat());
        central.extend(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    out.extend(&central);
    out.extend([b"PK\x05\x06".as_slice(), &[0; 4], &(entries.len() as u16).to_le_bytes(), &(entries.len() as u16).to_le_bytes(), &(central.len() as u32).to_le_bytes(), &cd_offset.to_le_bytes(), &0u16.to_le_bytes()].concat());
    out
}
