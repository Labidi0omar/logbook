//! Works out when the user was working: from commit times, from the sessions they
//! started by hand, and from when Claude Code worked for them.

use crate::config::SHORTEST_TIMED_SECONDS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    pub start: i64,
    pub end: i64,
    pub commits: u32,
    /// Started by hand, not worked out from commits.
    pub timed: bool,
}

/// One project's sessions. Time started by hand (`timed`, which never overlap)
/// wins over the rest. Time with Claude Code (`chats`) and the time worked out
/// from commits are joined where they overlap. `times` are in ascending order.
pub fn combine(
    times: &[i64],
    timed: &[(i64, i64)],
    chats: &[(i64, i64)],
    gap_minutes: u32,
    lead_in_minutes: u32,
) -> Vec<Session> {
    let within = |time: i64, (start, end): (i64, i64)| start <= time && time <= end;
    let mut sessions: Vec<Session> = timed
        .iter()
        .map(|&span| Session {
            start: span.0,
            end: span.1,
            commits: count(times, |time| within(time, span)),
            timed: true,
        })
        .collect();

    let outside: Vec<i64> = times
        .iter()
        .copied()
        .filter(|time| !timed.iter().any(|span| within(*time, *span)))
        .collect();
    let chats = union(chats.to_vec());
    let mut loose: Vec<Session> = Vec::new();
    let mut rest = outside.as_slice();
    for session in infer(&outside, gap_minutes, lead_in_minutes) {
        let (own, later) = rest.split_at(session.commits as usize);
        rest = later;
        let begin = own.first().map_or(session.start, |first| {
            // The lead-in is a guess. Claude Code knows when it was asked.
            let known = chats
                .iter()
                .find(|chat| session.start <= chat.1 && chat.0 <= *first);
            known.map_or(session.start, |chat| chat.0.max(session.start))
        });
        for (start, end) in cut(begin, session.end, timed) {
            let commits = count(own, |time| within(time, (start, end)));
            // Time cut off before the first commit is only lead-in, and the
            // user said when they really started.
            let only_lead_in = own.first().is_some_and(|first| end < *first);
            if !only_lead_in && (commits > 0 || start < end) {
                loose.push(Session {
                    start,
                    end,
                    commits,
                    timed: false,
                });
            }
        }
    }
    loose.extend(
        chats
            .iter()
            .flat_map(|chat| cut(chat.0, chat.1, timed))
            .filter(|(start, end)| end - start >= SHORTEST_TIMED_SECONDS)
            .map(|(start, end)| Session {
                start,
                end,
                commits: 0,
                timed: false,
            }),
    );
    sessions.extend(join(loose));
    sessions.sort_unstable_by_key(|session| session.start);
    sessions
}

/// Makes one session of the ones that overlap.
fn join(mut sessions: Vec<Session>) -> Vec<Session> {
    sessions.sort_unstable_by_key(|session| session.start);
    let mut joined: Vec<Session> = Vec::new();
    for session in sessions {
        match joined.last_mut() {
            Some(last) if session.start < last.end => {
                last.end = last.end.max(session.end);
                last.commits += session.commits;
            }
            _ => joined.push(session),
        }
    }
    joined
}

fn count(times: &[i64], matches: impl Fn(i64) -> bool) -> u32 {
    times.iter().map(|time| u32::from(matches(*time))).sum()
}

/// What is left of a span without the parts covered by `holes`.
fn cut(start: i64, end: i64, holes: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut left = vec![(start, end)];
    for &(from, to) in holes {
        left = left
            .into_iter()
            .flat_map(|(start, end)| {
                if to <= start || end <= from {
                    return vec![(start, end)];
                }
                let before = (start < from).then_some((start, from));
                let after = (to < end).then_some((to, end));
                before.into_iter().chain(after).collect()
            })
            .collect();
    }
    left
}

/// Sessions from commits alone. `times` are one project's commit times in ascending order, in seconds.
fn infer(times: &[i64], gap_minutes: u32, lead_in_minutes: u32) -> Vec<Session> {
    let gap = i64::from(gap_minutes) * 60;
    let lead_in = i64::from(lead_in_minutes) * 60;
    let mut sessions: Vec<Session> = Vec::new();
    for &time in times {
        match sessions.last_mut() {
            Some(session) if time - session.end < gap => {
                session.end = time;
                session.commits += 1;
            }
            previous => {
                // A lead-in longer than the gap must not reach into the session before.
                let earliest = previous.map_or(i64::MIN, |session| session.end);
                sessions.push(Session {
                    start: (time - lead_in).max(earliest),
                    end: time,
                    commits: 1,
                    timed: false,
                });
            }
        }
    }
    sessions
}

/// Joins overlapping spans, so time on two projects at once counts once.
pub fn union(mut spans: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    spans.sort_unstable();
    let mut joined: Vec<(i64, i64)> = Vec::new();
    for (start, end) in spans {
        match joined.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => joined.push((start, end)),
        }
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: i64 = 60;

    fn spans(minutes: &[i64], gap: u32, lead_in: u32) -> Vec<(i64, i64, u32)> {
        let times: Vec<i64> = minutes.iter().map(|m| m * MINUTE).collect();
        infer(&times, gap, lead_in)
            .iter()
            .map(|s| (s.start / MINUTE, s.end / MINUTE, s.commits))
            .collect()
    }

    #[test]
    fn one_commit_is_worth_the_lead_in() {
        assert_eq!(spans(&[1000], 90, 30), [(970, 1000, 1)]);
        assert!(spans(&[], 90, 30).is_empty());
    }

    #[test]
    fn a_gap_of_exactly_90_minutes_starts_a_new_session() {
        assert_eq!(spans(&[1000, 1089], 90, 30), [(970, 1089, 2)]);
        assert_eq!(
            spans(&[1000, 1090], 90, 30),
            [(970, 1000, 1), (1060, 1090, 1)]
        );
    }

    #[test]
    fn a_long_lead_in_never_overlaps_the_session_before() {
        assert_eq!(
            spans(&[1000, 1020], 10, 120),
            [(880, 1000, 1), (1000, 1020, 1)]
        );
    }

    /// Start, end, commits and whether it was started by hand, in minutes.
    fn combined(minutes: &[i64], timed: &[(i64, i64)]) -> Vec<(i64, i64, u32, bool)> {
        with_chats(minutes, timed, &[])
    }

    fn with_chats(
        minutes: &[i64],
        timed: &[(i64, i64)],
        chats: &[(i64, i64)],
    ) -> Vec<(i64, i64, u32, bool)> {
        let seconds = |spans: &[(i64, i64)]| -> Vec<(i64, i64)> {
            let spans = spans.iter();
            spans.map(|(a, b)| (a * MINUTE, b * MINUTE)).collect()
        };
        let times: Vec<i64> = minutes.iter().map(|m| m * MINUTE).collect();
        combine(&times, &seconds(timed), &seconds(chats), 90, 30)
            .iter()
            .map(|s| (s.start / MINUTE, s.end / MINUTE, s.commits, s.timed))
            .collect()
    }

    #[test]
    fn time_started_by_hand_replaces_the_inferred_time() {
        // The commit's lead-in would reach back to 975, before the real start.
        assert_eq!(combined(&[1005], &[(1000, 1060)]), [(1000, 1060, 1, true)]);
        // Without commits it still counts.
        assert_eq!(combined(&[], &[(1000, 1060)]), [(1000, 1060, 0, true)]);
    }

    #[test]
    fn work_around_a_timed_session_is_kept_without_overlap() {
        // One long inferred session, cut in two.
        assert_eq!(
            combined(&[980, 1020, 1065], &[(1000, 1060)]),
            [
                (950, 1000, 1, false),
                (1000, 1060, 1, true),
                (1060, 1065, 1, false)
            ]
        );
        // The lead-in of a later commit stops at the timed session, and doesn't
        // come out again on its other side.
        assert_eq!(
            combined(&[1015], &[(1000, 1010)]),
            [(1000, 1010, 0, true), (1010, 1015, 1, false)]
        );
    }

    #[test]
    fn time_with_claude_counts_without_a_commit() {
        assert_eq!(
            with_chats(&[], &[], &[(0, 20), (10, 30), (60, 70), (90, 90)]),
            [(0, 30, 0, false), (60, 70, 0, false)]
        );
    }

    #[test]
    fn time_with_claude_and_commits_count_once() {
        // Claude was asked at 1000, so the lead-in before that isn't added.
        assert_eq!(
            with_chats(&[1010], &[], &[(1000, 1020)]),
            [(1000, 1020, 1, false)]
        );
        // Also if the commit came a bit later.
        assert_eq!(
            with_chats(&[1015], &[], &[(1000, 1010)]),
            [(1000, 1015, 1, false)]
        );
        // Claude's other work that day stays its own session.
        assert_eq!(
            with_chats(&[1010], &[], &[(500, 520)]),
            [(500, 520, 0, false), (980, 1010, 1, false)]
        );
        // What was started by hand wins.
        assert_eq!(
            with_chats(&[1010], &[(1005, 1030)], &[(1000, 1040)]),
            [
                (1000, 1005, 0, false),
                (1005, 1030, 1, true),
                (1030, 1040, 0, false)
            ]
        );
    }

    #[test]
    fn overlapping_spans_are_joined() {
        assert_eq!(
            union(vec![(50, 60), (0, 10), (5, 20), (6, 8)]),
            [(0, 20), (50, 60)]
        );
    }
}
