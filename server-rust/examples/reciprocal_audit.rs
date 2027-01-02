//! Host RCPPS samples for the optional native row-preparation audit.
use std::io::{self, BufRead, Write};
use wot_offline_server::solver::native_reciprocal;

fn main() -> io::Result<()> {
    let mut output = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let bits: u32 = line?.parse().map_err(io::Error::other)?;
        let result = native_reciprocal(f32::from_bits(bits))
            .map_err(|e| io::Error::other(format!("{e:?}")))?;
        writeln!(output, "{}", result.to_bits())?;
    }
    output.flush()
}
