const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut index = 0;
    while index < table.len() {
        let mut remainder = index as u32;
        let mut bit = 0;
        while bit < 8 {
            let polynomial = if remainder & 1 != 0 {
                0xedb8_8320
            } else {
                0
            };
            remainder = (remainder >> 1) ^ polynomial;
            bit += 1;
        }
        table[index] = remainder;
        index += 1;
    }
    table
}

const TABLE: [u32; 256] = crc_table();

pub fn crc32(bytes: &[u8]) -> u32 {
    let remainder = bytes.iter().fold(u32::MAX, |remainder, byte| {
        let index = ((remainder as u8) ^ byte) as usize;
        TABLE[index] ^ (remainder >> 8)
    });
    !remainder
}
