//! Read-only structural check. No payload is extracted or installed.
use larp_formats::{texpack, ttpf};
use std::io::{Read, Seek, SeekFrom};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("expected a .ttpf or .txp file")?;
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut magic = [0; 8];
    file.read_exact(&mut magic)?;
    if magic == texpack::MAGIC {
        file.rewind()?;
        let mut bytes = [0; texpack::HEADER];
        file.read_exact(&mut bytes)?;
        let h = texpack::Header::decode(&bytes).map_err(|e| e.0)?;
        if h.file_len != len || h.index_len() > 128 << 20 {
            return Err("invalid pack length or oversized index".into());
        }
        file.seek(SeekFrom::Start(h.payload_end))?;
        let mut index = vec![0; h.index_len()];
        file.read_exact(&mut index)?;
        texpack::Pack::decode(&h, &index).map_err(|e| e.0)?;
        println!(
            "{} textures, {} units. Index only, seal and payload unchecked.",
            h.textures, h.units
        );
    } else {
        let archive = ttpf::Archive::read(len, |at, dest| {
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(dest)
        })?;
        let spans = archive.spans();
        println!(
            "{} records, {} blocks, {} spans",
            archive.records.len(),
            archive.blocks.len(),
            spans.len()
        );
        for span in spans {
            archive
                .check(&span)
                .map_err(|e| format!("record {} failed layout check: {e:?}", span.index))?;
        }
    }
    Ok(())
}
