pub fn allocate_stack_sizes(total: u16, count: usize, gap: u16) -> Vec<u16> {
    if count == 0 {
        return vec![];
    }
    let per = total / count as u16;
    vec![per.saturating_sub(gap); count]
}
