//! Which column tells the rows of a table from one another, whatever the table is of: what a blank cell of it is told by, and what a table
//! that readers filled in from many pages is known again by once it stands in the sheet.

/// The first column with a header whose cells are all filled, no two of them alike. None for a table with no rows under its headers, and
/// for one that begins further down the sheet, whose first row may be no headers at all.
pub(super) fn of(rows: &[Vec<String>], first_row: usize) -> Option<usize> {
    if first_row > 0 || rows.len() < 2 {
        return None;
    }
    let same = |cell: &str| cell.trim().to_lowercase();
    (0..rows[0].len()).find(|&column| {
        let mut seen = std::collections::HashSet::new();
        !rows[0][column].trim().is_empty() && rows[1..].iter().all(|row| !row[column].trim().is_empty() && seen.insert(same(&row[column])))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_of_any_table_are_told_by_the_first_column_that_can_tell_them() {
        let table = |rows: &[&[&str]]| rows.iter().map(|row| row.iter().map(|cell| cell.to_string()).collect()).collect::<Vec<Vec<String>>>();
        let gardens = table(&[&["Open", "Garden", "Fee"], &["yes", "Rose Garden", ""], &["yes", "Fern House", "4"]]);
        assert_eq!(of(&gardens, 0), Some(1), "two rows are open, so the first column tells neither from the other");
        assert_eq!(of(&gardens, 3), None, "what stands above it is not known");
        assert_eq!(of(&table(&[&["Garden", "Fee"], &["Fern House", "4"], &["fern house ", "5"]]), 0), Some(1));
        assert_eq!(of(&table(&[&["Garden"]]), 0), None);
        assert_eq!(of(&table(&[&["Garden", ""], &["", "4"]]), 0), None);
    }
}
