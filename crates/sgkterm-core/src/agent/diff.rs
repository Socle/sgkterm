// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lines a new content changes in a file, to be shown before it is
//! written.

/// Past this many lines of difference on a side, the whole part is shown as
/// replaced: the comparison would take too much.
const MOST: usize = 2000;

/// A line of the comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// In both.
    Same(String),
    /// Only in the former content.
    Gone(String),
    /// Only in the new one.
    New(String),
}

/// How `new` differs from `former`, line by line.
pub fn changes(former: &str, new: &str) -> Vec<Change> {
    let a: Vec<_> = former.lines().collect();
    let b: Vec<_> = new.lines().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (old, fresh) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let same = |line: &&str| Change::Same((*line).to_owned());
    let mut out: Vec<_> = a[..head].iter().map(same).collect();
    if old.len() > MOST || fresh.len() > MOST {
        out.extend(old.iter().map(|line| Change::Gone((*line).to_owned())));
        out.extend(fresh.iter().map(|line| Change::New((*line).to_owned())));
    } else {
        // The longest common run of lines, from each pair of positions on.
        let width = fresh.len() + 1;
        let mut common = vec![0u16; (old.len() + 1) * width];
        for i in (0..old.len()).rev() {
            for j in (0..fresh.len()).rev() {
                common[i * width + j] = if old[i] == fresh[j] {
                    common[(i + 1) * width + j + 1] + 1
                } else {
                    common[(i + 1) * width + j].max(common[i * width + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < old.len() || j < fresh.len() {
            if i < old.len() && j < fresh.len() && old[i] == fresh[j] {
                out.push(same(&old[i]));
                i += 1;
                j += 1;
            } else if i < old.len()
                && (j == fresh.len() || common[(i + 1) * width + j] >= common[i * width + j + 1])
            {
                out.push(Change::Gone(old[i].to_owned()));
                i += 1;
            } else {
                out.push(Change::New(fresh[j].to_owned()));
                j += 1;
            }
        }
    }
    out.extend(a[a.len() - tail..].iter().map(same));
    out
}
