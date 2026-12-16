//! Only infer a schema when a company research table has identifiable headers.
//! Other ranges (including partial edits and ordinary spreadsheets) are plain data.
use std::collections::HashSet;
pub(super) fn validate(rows: &mut [Vec<String>]) -> Result<Option<usize>, String> {
    let names: Vec<_> = rows[0]
        .iter()
        .map(|s| {
            s.trim()
                .trim_start_matches('~')
                .to_lowercase()
                .replace([' ', '_', '-'], "")
        })
        .collect();
    let find = |aliases: &[&str]| names.iter().position(|s| aliases.contains(&s.as_str()));
    let Some(company) = find(&[
        "회사명",
        "기업명",
        "회사",
        "기업",
        "스타트업명",
        "company",
        "companyname",
        "startup",
        "startupname",
        "name",
    ]) else {
        return Ok(None);
    };
    let Some(site) = find(&[
        "공식웹사이트",
        "웹사이트",
        "공식홈페이지",
        "홈페이지",
        "홈페이지url",
        "website",
        "officialwebsite",
        "websiteurl",
        "companywebsite",
        "companyurl",
    ]) else {
        return Ok(None);
    };
    let year = find(&[
        "설립연도",
        "설립년도",
        "창업연도",
        "founded",
        "yearfounded",
        "foundedyear",
        "foundingyear",
    ]);
    let description = find(&[
        "제품설명",
        "서비스설명",
        "productdescription",
        "description",
        "product",
        "제품소개",
    ]);
    if year.is_none() && description.is_none() {
        return Ok(None);
    }
    let url = |s: &str| {
        let s = s.trim();
        let parsed = url::Url::parse(s).or_else(|_| url::Url::parse(&format!("https://{s}")));
        !s.contains(char::is_whitespace)
            && parsed.is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https")
                    && url.host_str().is_some_and(|host| host.contains('.'))
                    && url.username().is_empty()
                    && url.password().is_none()
            })
    };
    let mut seen = HashSet::new();
    for (index, row) in rows.iter_mut().enumerate().skip(1) {
        let n = index + 1;
        for (i, cell) in row.iter_mut().enumerate() {
            if cell.trim().is_empty()
                || (i != company
                    && matches!(
                        cell.trim().to_lowercase().as_str(),
                        "-" | "—"
                            | "n/a"
                            | "unknown"
                            | "not found"
                            | "not disclosed"
                            | "미확인"
                            | "확인 불가"
                            | "정보 없음"
                            | "비공개"
                    ))
            {
                cell.clear();
            }
        }
        if (!row[site].is_empty() && !url(&row[site])) || description.is_some_and(|i| url(&row[i]))
        {
            return Err(format!(
                "column_mismatch: row {n} has a misplaced or invalid website. Check description and website order in sid.finalTable."
            ));
        }
        if let Some(i) = year
            && !row[i].is_empty()
            && !(row[i].len() == 4 && row[i].bytes().all(|c| c.is_ascii_digit()))
        {
            return Err(format!(
                "invalid_year: verify the founding year in row {n}."
            ));
        }
        if row[company].is_empty() {
            return Err(format!("missing_value: check the company name in row {n}."));
        }
        if !seen.insert(row[company].trim().to_lowercase()) {
            return Err(format!("duplicate_company: review row {n}."));
        }
    }
    Ok(Some(company))
}
