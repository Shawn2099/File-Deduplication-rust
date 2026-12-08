//! `query_groups`: filter, sort and page the stored groups. All user input is bound as
//! parameters; the only text spliced into SQL is fixed strings chosen by `match` and runs of
//! `?` placeholders.

use crate::paths::{fold, normalize_drive};
use crate::search;
use crate::StorageError;
use domain::{
    all_known_extensions, Category, FileRow, GroupPage, GroupQuery, GroupRow, ModifiedFilter,
    SortBy,
};
use rusqlite::types::Value;
use rusqlite::{params_from_iter, Connection};
use std::collections::HashMap;
use std::path::PathBuf;

/// Largest page `query_groups` returns, whatever the caller asks for.
pub const MAX_PAGE: u64 = 500;

const YEAR_SECS: i64 = 365 * 24 * 60 * 60;

fn placeholders(n: usize) -> String {
    vec!["?"; n].join(",")
}

fn order_by(sort: SortBy) -> &'static str {
    match sort {
        SortBy::ExtraSpaceDesc => "extra_bytes DESC, name_lower ASC, id ASC",
        SortBy::ModifiedDesc => {
            "newest_modified IS NULL, newest_modified DESC, name_lower ASC, id ASC"
        }
        SortBy::FileNameAsc => "name_lower ASC, id ASC",
        SortBy::FileNameDesc => "name_lower DESC, id ASC",
        SortBy::SizeDesc => "size_bytes DESC, name_lower ASC, id ASC",
        SortBy::SizeAsc => "size_bytes ASC, name_lower ASC, id ASC",
        SortBy::CopiesDesc => "copies DESC, name_lower ASC, id ASC",
        SortBy::CopiesAsc => "copies ASC, name_lower ASC, id ASC",
    }
}

/// Builds the WHERE clause (including the keyword) and its parameters.
fn where_clause(q: &GroupQuery, now: i64) -> (String, Vec<Value>) {
    let mut clauses: Vec<String> = Vec::new();
    let mut params: Vec<Value> = Vec::new();

    // The search rule lives in `search`: every needle is a bound parameter, so `%`, `_` and
    // `\` in the box are always literal.
    if let Some((clause, p)) = search::sql(&search::parse(&q.search)) {
        clauses.push(clause);
        params.extend(p);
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

    // Categories: a group matches when any copy has an extension of a chosen category.
    // "Other" is every extension not in a named category (including none).
    let mut cat_exts: Vec<&str> = Vec::new();
    let mut want_other = false;
    for key in &q.categories {
        match Category::from_key(key) {
            Some(Category::Other) => want_other = true,
            Some(c) => cat_exts.extend(c.extensions().iter().copied()),
            None => {}
        }
    }
    if !cat_exts.is_empty() || want_other {
        let mut parts: Vec<String> = Vec::new();
        if !cat_exts.is_empty() {
            parts.push(format!("f.ext_lower IN ({})", placeholders(cat_exts.len())));
            params.extend(cat_exts.iter().map(|e| Value::Text((*e).to_string())));
        }
        if want_other {
            let known = all_known_extensions();
            parts.push(format!(
                "f.ext_lower NOT IN ({})",
                placeholders(known.len())
            ));
            params.extend(known.into_iter().map(|e| Value::Text(e.to_string())));
        }
        clauses.push(format!(
            "EXISTS (SELECT 1 FROM file f WHERE f.group_id = grp.id AND ({}))",
            parts.join(" OR ")
        ));
    }

    // Last modified: the newest copy is older than N years (365-day years). A group with no
    // recorded date never matches.
    let years = match q.modified {
        ModifiedFilter::Any => 0,
        ModifiedFilter::Over1Year => 1,
        ModifiedFilter::Over3Years => 3,
        ModifiedFilter::Over5Years => 5,
    };
    if years > 0 {
        clauses.push("newest_modified < ?".into());
        params.push(Value::Integer(now - years * YEAR_SECS));
    }

    let sql = if clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", clauses.join(" AND "))
    };
    (sql, params)
}

pub(crate) fn query_groups(conn: &Connection, q: &GroupQuery) -> Result<GroupPage, StorageError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    query_groups_at(conn, q, now)
}

/// `query_groups` with an explicit "now" (unix seconds), so tests are deterministic.
pub(crate) fn query_groups_at(
    conn: &Connection,
    q: &GroupQuery,
    now: i64,
) -> Result<GroupPage, StorageError> {
    let (where_sql, params) = where_clause(q, now);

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
                    name_match: false,
                    folder_match: None,
                },
            ))
        })?;
        let kind = search::parse(&q.search);
        for row in rows {
            let (gid, mut file) = row?;
            if kind != search::Kind::Empty {
                (file.name_match, file.folder_match) =
                    search::explain(&kind, &file.file_name, &file.path.to_string_lossy());
            }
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
