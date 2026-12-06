//! `query_groups`: filter, sort and page the stored groups. All user input is bound as
//! parameters; the only text spliced into SQL is fixed strings chosen by `match` and runs of
//! `?` placeholders.

use crate::paths::{fold, normalize_drive};
use crate::StorageError;
use domain::{FileRow, GroupPage, GroupQuery, GroupRow, SizeFilter, SortBy};
use rusqlite::types::Value;
use rusqlite::{params_from_iter, Connection};
use std::collections::HashMap;
use std::path::PathBuf;

/// Largest page `query_groups` returns, whatever the caller asks for.
pub const MAX_PAGE: u64 = 500;

const MIB: i64 = 1024 * 1024;
const GIB: i64 = 1024 * MIB;

fn placeholders(n: usize) -> String {
    vec!["?"; n].join(",")
}

fn order_by(sort: SortBy) -> &'static str {
    match sort {
        SortBy::FileNameAsc => "name_lower ASC, id ASC",
        SortBy::FileNameDesc => "name_lower DESC, id ASC",
        SortBy::SizeDesc => "size_bytes DESC, name_lower ASC, id ASC",
        SortBy::SizeAsc => "size_bytes ASC, name_lower ASC, id ASC",
        SortBy::CopiesDesc => "copies DESC, name_lower ASC, id ASC",
        SortBy::CopiesAsc => "copies ASC, name_lower ASC, id ASC",
    }
}

/// Builds the WHERE clause (including the keyword) and its parameters.
fn where_clause(q: &GroupQuery) -> (String, Vec<Value>) {
    let mut clauses: Vec<String> = Vec::new();
    let mut params: Vec<Value> = Vec::new();

    // Substring match with `instr` rather than LIKE: no wildcard characters to escape, so
    // `%`, `_` and `\` in the search box are always literal.
    let needle: String = fold(q.search.trim()).replace('\0', "");
    if !needle.is_empty() {
        clauses.push(
            "(instr(name_lower, ?) > 0 OR EXISTS (SELECT 1 FROM file f \
             WHERE f.group_id = grp.id AND instr(f.path_lower, ?) > 0))"
                .into(),
        );
        params.push(Value::Text(needle.clone()));
        params.push(Value::Text(needle));
    }

    let exts: Vec<String> = q
        .extensions
        .iter()
        .map(|e| fold(e.trim().trim_start_matches('.')))
        .collect();
    if !exts.is_empty() {
        clauses.push(format!(
            "EXISTS (SELECT 1 FROM file f WHERE f.group_id = grp.id AND f.ext_lower IN ({}))",
            placeholders(exts.len())
        ));
        params.extend(exts.into_iter().map(Value::Text));
    }

    let drives: Vec<String> = q.drives.iter().map(|d| normalize_drive(d)).collect();
    if !drives.is_empty() {
        clauses.push(format!(
            "EXISTS (SELECT 1 FROM file f WHERE f.group_id = grp.id AND f.drive IN ({}))",
            placeholders(drives.len())
        ));
        params.extend(drives.into_iter().map(Value::Text));
    }

    // Sizes are per copy; MB and GB are binary (1 MB = 1,048,576 bytes), buckets half-open.
    let size_range: Option<(Option<i64>, Option<i64>)> = match q.size {
        SizeFilter::Any => None,
        SizeFilter::Lt1Mb => Some((None, Some(MIB))),
        SizeFilter::From1MbTo100Mb => Some((Some(MIB), Some(100 * MIB))),
        SizeFilter::From100MbTo1Gb => Some((Some(100 * MIB), Some(GIB))),
        SizeFilter::Gt1Gb => Some((Some(GIB), None)),
    };
    if let Some((lo, hi)) = size_range {
        if let Some(lo) = lo {
            clauses.push("size_bytes >= ?".into());
            params.push(Value::Integer(lo));
        }
        if let Some(hi) = hi {
            clauses.push("size_bytes < ?".into());
            params.push(Value::Integer(hi));
        }
    }

    let sql = if clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", clauses.join(" AND "))
    };
    (sql, params)
}

pub(crate) fn query_groups(conn: &Connection, q: &GroupQuery) -> Result<GroupPage, StorageError> {
    let (where_sql, params) = where_clause(q);

    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM grp{where_sql}"),
        params_from_iter(params.iter()),
        |r| r.get(0),
    )?;

    let limit = q.limit.min(MAX_PAGE) as i64;
    let offset = i64::try_from(q.offset).unwrap_or(i64::MAX);
    if limit == 0 {
        return Ok(GroupPage {
            total_matching: total as u64,
            groups: Vec::new(),
        });
    }

    let mut page_params = params;
    page_params.push(Value::Integer(limit));
    page_params.push(Value::Integer(offset));
    let mut stmt = conn.prepare(&format!(
        "SELECT id, file_name, size_bytes, copies FROM grp{where_sql} \
         ORDER BY {} LIMIT ? OFFSET ?",
        order_by(q.sort)
    ))?;
    let mut groups: Vec<(i64, GroupRow)> = stmt
        .query_map(params_from_iter(page_params.iter()), |r| {
            let id: i64 = r.get(0)?;
            Ok((
                id,
                GroupRow {
                    id: id.to_string(),
                    name: r.get(1)?,
                    size_bytes: r.get::<_, i64>(2)? as u64,
                    copies: r.get::<_, i64>(3)? as u64,
                    files: Vec::new(),
                },
            ))
        })?
        .collect::<Result<_, _>>()?;

    if !groups.is_empty() {
        let ids: Vec<Value> = groups.iter().map(|(id, _)| Value::Integer(*id)).collect();
        let mut fstmt = conn.prepare(&format!(
            "SELECT id, group_id, file_name, path FROM file WHERE group_id IN ({}) ORDER BY id",
            placeholders(ids.len())
        ))?;
        let mut by_group: HashMap<i64, Vec<FileRow>> = HashMap::new();
        let rows = fstmt.query_map(params_from_iter(ids.iter()), |r| {
            Ok((
                r.get::<_, i64>(1)?,
                FileRow {
                    id: r.get::<_, i64>(0)? as u64,
                    file_name: r.get(2)?,
                    path: PathBuf::from(r.get::<_, String>(3)?),
                },
            ))
        })?;
        for row in rows {
            let (gid, file) = row?;
            by_group.entry(gid).or_default().push(file);
        }
        for (id, g) in &mut groups {
            g.files = by_group.remove(id).unwrap_or_default();
        }
    }

    Ok(GroupPage {
        total_matching: total as u64,
        groups: groups.into_iter().map(|(_, g)| g).collect(),
    })
}
