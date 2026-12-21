//! This file asks each cell of a grid in a child process. A grid uses it for the calls that can end
//! or hang the process that asks them.
//!
//! A segmentation fault ends a process and no `catch_unwind` reaches it, and a call may never
//! return. A grid whose cells can make Polars read memory it does not own, or make it wait, asks
//! the engine and Polars in a child: the test starts its own test binary again, to serve cells over
//! its standard input and output, and reads one answer for each. Where the child ends, the cell is
//! sorted as what it did: the process the engine was asked in ended, or, where the engine had
//! answered, the process Polars was asked in did, which is the outcome
//! [`ChildEnded`](Kind::ChildEnded). Where the child does not answer in time, it is ended, and the
//! cell is [`NotAnswered`](Kind::NotAnswered), "Polars did not answer in N seconds". The next cell
//! is asked in a child started again, and the run goes on.
//!
//! A file that holds `Cells::new` marks a grid whose cells are asked in a child. The grids
//! `group_window`, `window_keys` and `struct_angle` are of this kind.
//!
//! A line of the child's output that holds `@@` is the protocol, from there on, and the rest, which
//! the test harness prints, is ignored. Every wait for the child has a deadline.
//!
//! A Unix signal, a Windows access violation or a Windows fail-fast exception is the end of the
//! process the cell was asked in.
//! The harness assumes the test program can start itself again by its own path and that the test
//! harness and protocol share the child's standard output. Other exit statuses are failures of
//! the harness, which no cell is judged by.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use dageist_catalog::allowed::Context;
use dageist_fuzz::grid::{Grid, Kind as GridKind};

use super::panic_support::{Came, Cell, Kind, Said, Verdict, polars_of, ran, sort};

/// The variable that tells a started test program which grid's cells to serve.
const SERVING: &str = "DAGEIST_GRID_SERVES";

/// How much sooner than the framework's deadline for a cell the child's is, so that a child that
/// does not answer is ended and read here, and not by the framework ending the process.
const MARGIN: Duration = Duration::from_secs(10);

/// The longest a cell is given to be answered: the deadline the framework gives a cell, which its
/// own variable `DAGEIST_GRID_DEADLINE_SECS` sets and which is a minute where it is unset, less a
/// margin.
fn deadline() -> Duration {
    let seconds = std::env::var("DAGEIST_GRID_DEADLINE_SECS")
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
        .unwrap_or(60);
    Duration::from_secs(seconds)
        .saturating_sub(MARGIN)
        .max(Duration::from_secs(5))
}

/// The longest a child that has closed its output is waited for, before it is ended.
const WAIT: Duration = Duration::from_secs(10);

/// The beginning of the id of a cell that only Polars is asked of, as a control.
const ONLY_POLARS: &str = "polars ";

/// The marker of a line of the protocol.
const MARK: &str = "@@";

/// Serves the cells of the grid `grid` of the process that asked for them, until its input ends:
/// each line is the id of a cell, which `make` turns into the cell and the context it stands in.
/// It answers where its own process was asked to serve this grid, and returns at once otherwise.
pub(super) fn serve(grid: &str, make: impl Fn(&str) -> Result<(Cell, Context), String>) {
    if std::env::var(SERVING).map_or(true, |named| named != grid) {
        return;
    }
    std::panic::set_hook(Box::new(|_| {}));
    for line in std::io::stdin().lock().lines() {
        let Ok(id) = line else { return };
        if let Some(only) = id.strip_prefix(ONLY_POLARS) {
            match make(only) {
                Err(reason) => say("P", &format!("unbuildable {reason}")),
                Ok((cell, _)) => {
                    // The harness's engine sets up the process Polars runs in, as it does before
                    // Polars is asked of a cell of a grid.
                    let _ = dageist_polars_fuzz::fixture_engine();
                    say("P", &said_words(&polars_of(&cell)));
                }
            }
            continue;
        }
        match make(&id) {
            Err(reason) => say("V", &format!("unbuildable|{reason}")),
            Ok((cell, context)) => {
                let engine = ran(&cell);
                say("E", &came_words(&engine));
                let polars = polars_of(&cell);
                let verdict = sort(&cell, context, &engine, Some(&polars));
                let at = Kind::ALL
                    .iter()
                    .position(|kind| *kind == verdict.0)
                    .unwrap_or_default();
                say("V", &format!("{at}|{}", verdict.1));
            }
        }
    }
}

fn say(tag: &str, text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{MARK}{tag}|{}", text.replace('\n', " "));
    let _ = out.flush();
}

/// What Polars said, in words.
fn said_words(polars: &Said) -> String {
    match polars {
        Said::Rows(rows) => format!("gives {} rows", rows.height()),
        Said::Refuses(said) => format!("refuses: {said}"),
        Said::Panics(said) => format!("panics: {said}"),
        Said::Ends(how) => format!("ends: {how}"),
        Said::Wrong(why) => format!("gives wrong keys: {why}"),
    }
}

/// What the engine did, in the words the protocol carries: a tag and what it said.
fn came_words(engine: &Came) -> String {
    match engine {
        Came::Rows(kept) => format!("rows|{kept}"),
        Came::Walk(said) => format!("walk|{said}"),
        Came::Panicked(said) => format!("panicked|{said}"),
        Came::Ended(said) => format!("ended|{said}"),
        other => format!("failed|{other:?}"),
    }
}

/// What the engine did, read back from its words, for a cell whose process ended after it.
fn came_of(words: &str) -> Came {
    let (kind, said) = words.split_once('|').unwrap_or((words, ""));
    match kind {
        "rows" => Came::Rows(said.parse().unwrap_or_default()),
        "walk" => Came::Walk(said.to_owned()),
        "panicked" => Came::Panicked(said.to_owned()),
        "ended" => Came::Ended(said.to_owned()),
        _ => Came::Failed(said.to_owned()),
    }
}

/// The child that serves the cells of a grid, and the answers it gives.
struct Live {
    child: Child,
    input: ChildStdin,
    lines: Receiver<String>,
}

/// The cells of one grid, asked in a child.
pub(super) struct Cells {
    grid: &'static str,
    /// The test of the grid that serves its cells, named as the test program lists it.
    test: &'static str,
    live: Mutex<Option<Live>>,
}

/// What the tally of a grid says of where its cells are asked, where each is asked in a child.
pub(super) const ASKED_IN_A_CHILD: &str = "each cell in a child process, which is ended where the cell ends it or does not answer in time, and started again for the next cell";

impl Cells {
    pub(super) const fn new(grid: &'static str, test: &'static str) -> Self {
        Self {
            grid,
            test,
            live: Mutex::new(None),
        }
    }

    /// The grid of these cells, whose tally says that each cell is asked in a child.
    pub(super) fn grid<P: Default + 'static>(&self) -> Grid<P> {
        Grid::new(self.grid).asked(ASKED_IN_A_CHILD)
    }

    fn start(&self) -> Live {
        let program = std::env::current_exe().expect("the test program's own path is known");
        let mut child = Command::new(program)
            .args(["--exact", self.test, "--nocapture", "--test-threads", "1"])
            .env(SERVING, self.grid)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the test program starts again");
        let input = child.stdin.take().expect("a piped input");
        let output = child.stdout.take().expect("a piped output");
        let (sender, lines) = channel();
        std::thread::spawn(move || {
            // Bytes, not a string: a line that is no valid UTF-8 is read as far as it goes, and the
            // thread ends only where the output does.
            let mut reader = BufReader::new(output);
            let mut bytes = Vec::new();
            loop {
                bytes.clear();
                match reader.read_until(b'\n', &mut bytes) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
                let line = String::from_utf8_lossy(&bytes);
                // The test harness begins the first line it prints after the name of the test.
                if let Some((_, protocol)) = line.split_once(MARK)
                    && sender.send(protocol.trim_end().to_owned()).is_err()
                {
                    return;
                }
            }
        });
        Live {
            child,
            input,
            lines,
        }
    }

    /// What the engine and Polars each did of the cell `id`, sorted: asked in the child, and where
    /// the child is terminated by a signal or a fatal Windows exception, sorted as the end of the
    /// process the question was asked in. A timeout is sorted as an unanswered cell. Other
    /// failures of the harness make the cell unbuildable.
    pub(super) fn judge(&self, id: &str, cell: &Cell, context: Context) -> Verdict {
        let mut held = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        let live = held.get_or_insert_with(|| self.start());
        let mut engine = None;
        let ended = if let Err(error) =
            writeln!(live.input, "{id}").and_then(|()| live.input.flush())
        {
            // A child that ended before it was asked has ended on an earlier cell's end or on its
            // own: what it says is the same as for one that ends in the middle of the cell.
            match how_it_ended(&mut live.child) {
                Ending::Other(how) => Ending::Other(format!("it was not asked: {error}; {how}")),
                ended => ended,
            }
        } else {
            let limit = deadline();
            loop {
                match live.lines.recv_timeout(limit) {
                    Ok(line) => {
                        let (tag, words) = line.split_once('|').unwrap_or((&line, ""));
                        match tag {
                            "E" => engine = Some(came_of(words)),
                            _ => return answer(words),
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        let _ = live.child.kill();
                        let _ = live.child.wait();
                        break Ending::NotAnswered(limit);
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        break how_it_ended(&mut live.child);
                    }
                }
            }
        };
        *held = None;
        match ended {
            Ending::Abnormal(how) => match engine {
                Some(engine) => sort(cell, context, &engine, Some(&Said::Ends(how))),
                None => sort(
                    cell,
                    context,
                    &Came::Ended(how.clone()),
                    Some(&Said::Ends(how)),
                ),
            },
            Ending::NotAnswered(limit) => Verdict(Kind::NotAnswered, not_answered(limit)),
            Ending::Other(how) => Verdict(
                Kind::Unbuildable,
                format!("the child that serves the cells failed: {how}"),
            ),
        }
    }
}

/// What a cell is said to be where its child did not answer in `limit`.
fn not_answered(limit: Duration) -> String {
    format!("Polars did not answer in {} seconds", limit.as_secs())
}

impl Cells {
    /// What Polars alone says of the cell `id`, asked in the child as a control: its words, which
    /// begin with `ends` where the child ended by a signal or fatal Windows exception, and with
    /// `failed` where the harness did.
    pub(super) fn polars_says(&self, id: &str) -> String {
        let mut held = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        let live = held.get_or_insert_with(|| self.start());
        let ended = if let Err(error) =
            writeln!(live.input, "{ONLY_POLARS}{id}").and_then(|()| live.input.flush())
        {
            Ending::Other(format!("it was not asked: {error}"))
        } else {
            let limit = deadline();
            match live.lines.recv_timeout(limit) {
                Ok(line) => {
                    return line
                        .strip_prefix("P|")
                        .unwrap_or("failed: it answered out of turn")
                        .to_owned();
                }
                Err(RecvTimeoutError::Timeout) => {
                    let _ = live.child.kill();
                    let _ = live.child.wait();
                    Ending::NotAnswered(limit)
                }
                Err(RecvTimeoutError::Disconnected) => how_it_ended(&mut live.child),
            }
        };
        *held = None;
        match ended {
            Ending::Abnormal(how) => format!("ends: {how}"),
            Ending::NotAnswered(limit) => format!("did not answer: {}", not_answered(limit)),
            Ending::Other(how) => format!("failed: {how}"),
        }
    }
}

/// The verdict of a cell the child sorted: the index of its kind, and its words.
fn answer(words: &str) -> Verdict {
    let (kind, said) = words.split_once('|').unwrap_or((words, ""));
    if kind == "unbuildable" {
        return Verdict(Kind::Unbuildable, said.to_owned());
    }
    let kind = kind
        .parse::<usize>()
        .ok()
        .and_then(|at| Kind::ALL.get(at).copied())
        .unwrap_or(Kind::Differs);
    Verdict(kind, said.to_owned())
}

/// How a child ended: by a signal or fatal Windows exception, by not answering in time, or
/// otherwise, which is no end of a cell.
enum Ending {
    Abnormal(String),
    /// It gave no answer in this long, and was ended.
    NotAnswered(Duration),
    Other(String),
}

/// How a child whose output has closed ended. It is waited for no longer than [`WAIT`], and ended
/// where it is still alive, which is no end of a cell's: a child that closes its output and lives
/// on is a failure of the harness.
fn how_it_ended(child: &mut Child) -> Ending {
    let until = Instant::now() + WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return of_status(status),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Ending::Other(format!("it closed its output and lived on {WAIT:?}"));
            }
            Err(error) => return Ending::Other(format!("it could not be waited for: {error}")),
        }
    }
}

/// The abnormal termination evidenced by the platform's status, or a failure of the harness.
fn of_status(status: ExitStatus) -> Ending {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;

        if let Some(signal) = status.signal() {
            return Ending::Abnormal(format!("it was ended by signal {signal}"));
        }
    }
    #[cfg(windows)]
    {
        const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;
        const STATUS_FAIL_FAST: u32 = 0xC000_0409;
        let code = status.code().map(i32::cast_unsigned);
        let exception = match code {
            Some(STATUS_ACCESS_VIOLATION) => Some("access violation"),
            Some(STATUS_FAIL_FAST) => Some("fail-fast exception"),
            _ => None,
        };
        if let (Some(code), Some(exception)) = (code, exception) {
            return Ending::Abnormal(format!(
                "it was ended by Windows {exception} (0x{code:08X})"
            ));
        }
    }
    Ending::Other(format!("it exited with {status}"))
}

#[cfg(windows)]
#[test]
fn fatal_windows_exceptions_end_a_cell_but_a_normal_exit_does_not() {
    use std::os::windows::process::ExitStatusExt;

    assert!(matches!(
        of_status(ExitStatus::from_raw(0xC000_0005)),
        Ending::Abnormal(how) if how == "it was ended by Windows access violation (0xC0000005)"
    ));
    assert!(matches!(
        of_status(ExitStatus::from_raw(0xC000_0409)),
        Ending::Abnormal(how) if how == "it was ended by Windows fail-fast exception (0xC0000409)"
    ));
    for code in [0, 1, 70, 101, u32::MAX] {
        assert!(matches!(
            of_status(ExitStatus::from_raw(code)),
            Ending::Other(_)
        ));
    }
}

/// The grid the tests of a child that does not answer serve cells of.
const HANG_GRID: &str = "child-hang";
const HANG_SERVES: &str = "child::serves_the_cells_of_the_test_of_a_child_that_does_not_answer";

static HANG_CELLS: Cells = Cells::new(HANG_GRID, HANG_SERVES);

/// A cell Polars and the engine agree on: a select of one column, on a table of three rows.
fn plain_cell() -> (Cell, Context) {
    use dageist_polars_fuzz::doc::column;
    use polars::prelude::col;

    use super::panic_support::{Made, at, tables};
    let context = Context::all()
        .into_iter()
        .find(|held| {
            held.outer() == dageist_catalog::allowed::Outer::Select && held.nested().is_none()
        })
        .expect("the context of a select");
    let made = Made {
        json: column("n"),
        native: Box::new(|prefix| col(format!("{prefix}n"))),
        is_string: false,
    };
    let (table, other) = tables(&[], &[], 3);
    (at(context, made, table, other).expect("a cell"), context)
}

/// Serves the cells of the test of a child that does not answer: the cell `hang` is never
/// answered, and any other is a plain cell.
#[test]
fn serves_the_cells_of_the_test_of_a_child_that_does_not_answer() {
    serve(HANG_GRID, |id| {
        if id == "hang" {
            loop {
                std::thread::park();
            }
        }
        Ok(plain_cell())
    });
}

#[test]
fn a_cell_a_child_does_not_answer_is_not_answered_and_the_next_cell_is_asked_of_a_new_child() {
    const TEST: &str = "child::a_cell_a_child_does_not_answer_is_not_answered_and_the_next_cell_is_asked_of_a_new_child";
    // The deadline of a cell is the framework's less a margin of ten seconds, and at least five.
    super::support::in_fresh_process(
        TEST,
        || vec![("DAGEIST_GRID_DEADLINE_SECS", "15".to_owned())],
        || {
            let (cell, context) = plain_cell();
            let hung = HANG_CELLS.judge("hang", &cell, context);
            assert_eq!(hung.0.words(), "Polars did not answer", "{}", hung.1);
            assert_eq!(hung.1, "Polars did not answer in 5 seconds");
            // The child that did not answer is ended, and the next cell meets another.
            let next = HANG_CELLS.judge("fine", &cell, context);
            assert_eq!(next.0, Kind::Agreed, "{}", next.1);
        },
    );
}

#[test]
fn a_grid_run_in_a_process_of_its_own_or_asked_in_a_child_builds_the_grid_that_says_so_in_its_tally()
 {
    // The grids that are run in a process of their own, or whose cells are asked in a child, are
    // built by the function that gives them the words their tally says it with: a file that does
    // either and names the framework's grid itself would say nothing of it.
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/grids");
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .expect("the folder of the grids is read")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .collect();
    files.sort();
    let mut checked = 0;
    let mut naming_the_grid = Vec::new();
    for path in files {
        // The first defines what the others use, and names it in the words this test looks for;
        // the second runs its grids in a process of their own for the environment of the zone
        // policy it sets there, and no cell of them ends or hangs a process.
        if path
            .file_name()
            .is_some_and(|name| name == "child.rs" || name == "timezone.rs")
        {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("a grid's file is read");
        let isolated = source.contains("in_fresh_process(") || source.contains("Cells::new(");
        if !isolated {
            continue;
        }
        checked += 1;
        if source.contains("Grid::<") {
            naming_the_grid.push(path.display().to_string());
        }
    }
    assert!(checked >= 10, "only {checked} files were checked");
    assert!(
        naming_the_grid.is_empty(),
        "these files build the framework's grid by hand, so that its tally does not say how its \
         cells are asked: {naming_the_grid:?}"
    );
}

#[test]
fn the_grids_built_for_a_child_and_for_a_process_of_its_own_say_how_their_cells_are_asked() {
    use super::panic_support::{ASKED_IN_A_PROCESS_OF_ITS_OWN, grid_in_a_process_of_its_own};
    use dageist_fuzz::grid::{Choices, Judged};

    let one = || Choices::of("one", [("one", ())]);
    let judged = |_: &()| Judged::new(Verdict(Kind::Agreed, String::new()));
    let child = HANG_CELLS
        .grid::<()>()
        .axis(one(), |_, ()| {})
        .judge(judged);
    assert_eq!(child.asked(), Some(ASKED_IN_A_CHILD));
    let tally = child.tally(&[]);
    assert_eq!(tally.asked, Some(ASKED_IN_A_CHILD));
    assert_eq!(tally.cells, 1);
    let own = grid_in_a_process_of_its_own::<()>("one-of-its-own")
        .axis(one(), |_, ()| {})
        .judge(judged);
    assert_eq!(own.asked(), Some(ASKED_IN_A_PROCESS_OF_ITS_OWN));
    // A grid built by the framework alone says nothing of it.
    let run = dageist_fuzz::grid::Grid::<()>::new("asked-in-the-run")
        .axis(one(), |_, ()| {})
        .judge(judged);
    assert_eq!(run.asked(), None);
}
