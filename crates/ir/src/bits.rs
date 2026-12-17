/// 1 バイトの中で、先に送るビットがどちらの端か
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitOrder {
    LsbFirst,
    MsbFirst,
}

/// ビット列を 8 個ずつバイトにまとめる。ビット数が 8 の倍数でなければ None（B1）
pub fn to_bytes(bits: &[bool], order: BitOrder) -> Option<Vec<u8>> {
    if bits.len() % 8 != 0 {
        return None;
    }
    Some(bits.chunks(8).map(|byte| byte.iter().enumerate().fold(0, |acc, (i, &bit)| acc | u8::from(bit) << shift(i, order))).collect())
}

pub fn from_bytes(bytes: &[u8], order: BitOrder) -> Vec<bool> {
    bytes.iter().flat_map(|&byte| (0..8).map(move |i| byte >> shift(i, order) & 1 == 1)).collect()
}

/// バイトの中で i 番目（0〜7）に送るビットの桁
fn shift(i: usize, order: BitOrder) -> usize {
    match order {
        BitOrder::LsbFirst => i,
        BitOrder::MsbFirst => 7 - i,
    }
}

/// 行の間で値がそろっていない位置（昇順）。行の長さがそろっていなければ None（V1）
pub fn varying_positions<T: Eq>(rows: &[&[T]]) -> Option<Vec<usize>> {
    let Some((first, rest)) = rows.split_first() else {
        return Some(Vec::new());
    };
    if rest.iter().any(|row| row.len() != first.len()) {
        return None;
    }
    // 等しさは推移するので、異なる 2 行があることと、先頭の行と異なる行があることは同じ
    Some((0..first.len()).filter(|&i| rest.iter().any(|row| row[i] != first[i])).collect())
}
