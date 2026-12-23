//! What is made of each thing the parts and the person say, one at a time. The parts here are names alone, so that who says
//! what at which moment is the test's to choose; the whole of it at work is in `conduct::end_to_end::side_by_side`.

use std::sync::{Arc, Mutex, mpsc::TryRecvError};

use serde_json::json;

use super::*;
use crate::{
    conduct::{
        Beside, Lines, RunBrowser, RunHost,
        abilities::Bench,
        browser_run::agent,
        end_to_end::{Scripted, begin},
        inbox::Inbox,
        options::RunOptions,
        watch::Watch,
        workers::order,
    },
    learn::Proposal,
    mission::MadeFile,
    run::{Agent, Question},
    task::{By, Irreversible, Milestone},
    testing::Folder,
    tools::Tool,
};

/// What the platform was asked for, and what it was told became of tabs.
#[derive(Default)]
struct Asked {
    beside: Mutex<Vec<PieceId>>,
    over: Mutex<Vec<bool>>,
}

/// A platform that carries so many parts, and has no tab for one: a test puts them at work itself.
struct Desk {
    carries: usize,
    asked: Arc<Asked>,
}

impl RunHost for Desk {
    fn page_in_view(&self) -> Option<(String, String)> {
        None
    }
    fn browser(&self, _tabs: bool, _read_only: bool) -> Box<dyn RunBrowser> {
        unreachable!("no part works here")
    }
    fn on_sites(&self, _sites: &[String], _address: &str) -> bool {
        unreachable!("no scheduled run")
    }
    fn carries(&self) -> usize {
        self.carries
    }
    fn beside(&self, piece: PieceId, _title: &str) -> Option<Beside> {
        self.asked.beside.lock().unwrap().push(piece);
        None
    }
    fn over(&self, keep: bool) {
        self.asked.over.lock().unwrap().push(keep);
    }
}

/// Whoever gives parts out, with the person on the line.
struct Room {
    lines: Lines,
    told: Arc<Mutex<Vec<Told>>>,
    person: Option<Sender<RunCommand>>,
    asked: Arc<Asked>,
    options: RunOptions,
    agent: Agent,
    bench: Bench,
    order: Order,
    folder: Folder,
}

const NORTH: &str = "https://north.example/";
const SOUTH: &str = "https://south.example/";

/// A room where `carries` parts work at once, with a part for each of `pages`: A, B, C and so on.
fn room(name: &str, carries: usize, pages: &[&str]) -> Room {
    let folder = Folder::new(name);
    let (job, mut lines, seen, person, _) = begin(name, "Ask each shop", Scripted::new("act", "{}", &Arc::default()));
    let asked = Arc::<Asked>::default();
    lines.host = Box::new(Desk { carries, asked: asked.clone() });
    let watch = Watch { teller: lines.teller.clone(), cancelled: lines.cancelled.clone(), on_call: None };
    let agent = agent(&job.options, "driving", folder.path(), &watch);
    let bench = Bench::new(&job.options, &job.chat, None, folder.path(), &lines.cancelled);
    let parts: Vec<_> = pages.iter().zip('A'..).map(|(page, title)| json!({"title": title.to_string(), "task": format!("Ask {title}"), "url": page})).collect();
    let order = order::read(&json!({"parts": parts, "together": "Ask for the price.", "done_when": "the price is read", "tell": ["price"]}), &bench.files).unwrap();
    Room { lines, told: seen.told, person: Some(person), asked, options: job.options, agent, bench, order, folder }
}

impl Room {
    fn with<R>(&self, work: impl FnOnce(Going<'_>) -> R) -> R {
        self.with_lead(Task::new("Ask each shop"), work)
    }

    fn with_lead<R>(&self, lead: Task, work: impl FnOnce(Going<'_>) -> R) -> R {
        let inbox = Inbox::new(&self.lines.commands);
        let crews = Crews::new(&self.agent, "lead", "driving", &self.options, &self.bench, self.folder.path(), &self.lines, &inbox);
        work(Going::new(&crews, 1, &self.order, lead, Given::default()))
    }

    /// What was told since the last time.
    fn told(&self) -> Vec<Told> {
        std::mem::take(&mut *self.told.lock().unwrap())
    }

    fn says(&self, command: RunCommand) {
        self.person.as_ref().expect("the person is there").send(command).unwrap();
    }

    /// The part is over, and stands so.
    fn over(&self, going: &mut Going<'_>, at: usize, state: PieceState) {
        let came = Came { state, said: "It ended.".into(), page: "https://north.example/end".into(), ..Came::default() };
        let host = Box::new(Desk { carries: 0, asked: self.asked.clone() });
        going.hear((at, Said::Over(Box::new(Over { came, run: format!("run-{at}"), host }))));
    }
}

/// Puts the part at work, and gives its end of the line.
fn at_work(going: &mut Going<'_>, at: usize) -> Receiver<RunCommand> {
    let (say, line) = mpsc::channel();
    let part = &mut going.parts[at];
    (part.say, part.live, part.began) = (Some(say), true, Some(Instant::now()));
    part.piece.state = PieceState::Working;
    line
}

fn hears(going: &mut Going<'_>, at: usize, told: Told) {
    going.hear((at, Said::Told(told)));
}

fn message(text: &str) -> RunCommand {
    RunCommand::Message { text: text.into() }
}

fn question(id: &str, text: &str) -> Question {
    Question { id: id.into(), text: text.into(), ..Question::default() }
}

fn leave(id: &str) -> Question {
    Question { allows: Some(Irreversible::Pay), ..question(id, "May I pay 12 €?") }
}

fn nothing(line: &Receiver<RunCommand>) -> bool {
    line.try_recv() == Err(TryRecvError::Empty)
}

fn let_go(line: &Receiver<RunCommand>) -> bool {
    line.try_recv() == Err(TryRecvError::Disconnected)
}

#[test]
fn a_stop_lets_go_of_all_and_no_more_begin() {
    let room = room("crew-stop", 3, &[NORTH, NORTH, NORTH]);
    room.with(|mut going| {
        let (one, two) = (at_work(&mut going, 0), at_work(&mut going, 1));
        hears(&mut going, 0, Told::Paused("Sign in".into()));
        going.hear_a_stop();
        assert!(nothing(&one) && nothing(&two) && going.more_can_begin());
        room.lines.cancelled.store(true, Ordering::Release);
        going.hear_a_stop();
        assert!(let_go(&one) && let_go(&two) && !going.more_can_begin());
        assert!(going.end().is_none(), "what came is told to nobody");
    });
    room.lines.cancelled.store(false, Ordering::Release);
    assert!(room.with(|going| going.end().is_some()));
}

#[test]
fn enough_done_lets_go_of_those_that_wait_and_they_are_left() {
    let mut room = room("crew-enough", 4, &[NORTH, NORTH, NORTH, NORTH]);
    room.order.enough = 1;
    room.with(|mut going| {
        let (_one, two, three) = (at_work(&mut going, 0), at_work(&mut going, 1), at_work(&mut going, 2));
        hears(&mut going, 1, Told::Paused("Sign in".into()));
        going.let_go_of_the_unwanted();
        assert!(nothing(&two), "none is done yet");
        room.over(&mut going, 0, PieceState::Done);
        going.let_go_of_the_unwanted();
        assert!(let_go(&two) && nothing(&three) && !going.more_can_begin(), "one at work goes on");
        room.over(&mut going, 1, PieceState::NeedsPerson);
        room.over(&mut going, 2, PieceState::NeedsPerson);
        assert_eq!([1, 2].map(|at| going.parts[at].piece.state), [PieceState::Left, PieceState::NeedsPerson], "the one let go was not wanted any more");
    });
    assert_eq!(*room.asked.over.lock().unwrap(), [false, false, true], "a tab is kept for the person where one is still needed");
}

#[test]
fn one_that_waits_gives_its_place_away_up_to_as_many_again() {
    let room = room("crew-places", 2, &[NORTH; 7]);
    room.with(|mut going| {
        let mut lines = Vec::new();
        let mut begins = |going: &mut Going<'_>, at| {
            assert!(going.has_room(), "part {at}");
            lines.push(at_work(going, at));
        };
        begins(&mut going, 0);
        begins(&mut going, 1);
        assert!(!going.has_room(), "two are carried");
        for at in 0..2 {
            hears(&mut going, at, Told::Paused("Sign in".into()));
            begins(&mut going, at + 2);
        }
        assert!(!going.has_room());
        hears(&mut going, 2, Told::Paused("Sign in".into()));
        assert!(!going.has_room(), "four tabs are open for two that are carried");
        room.over(&mut going, 3, PieceState::Done);
        assert!(going.has_room());
        going.full = true;
        assert!(!going.has_room(), "the platform has no more tabs");
        room.over(&mut going, 0, PieceState::Failed);
        assert!(going.has_room(), "until one closes");
    });
}

#[test]
fn a_tab_is_asked_for_apart_from_the_last_and_not_again_until_one_closes() {
    let room = room("crew-tabs", 3, &[NORTH, NORTH, NORTH]);
    let shared = Shared { options: &room.options, bench: &room.bench, folder: room.folder.path(), model: "driving", cancelled: room.lines.cancelled.clone(), on_call: None };
    let asked = || room.asked.beside.lock().unwrap().iter().map(|piece| (piece.crew, piece.piece)).collect::<Vec<_>>();
    room.with(|mut going| {
        thread::scope(|scope| {
            let _one = at_work(&mut going, 0);
            going.begun = Some(Instant::now() + Duration::from_secs(5));
            going.begin(scope, &shared);
            assert!(asked().is_empty(), "one began only now");
            going.begun = None;
            for _ in 0..3 {
                going.begin(scope, &shared);
            }
            assert_eq!(asked(), [(1, 2)], "there is no more tab, and one is asked for once");
            assert!(going.more_can_begin(), "the one at work gives its tab back");
            room.over(&mut going, 0, PieceState::Done);
            going.begin(scope, &shared);
            assert_eq!(asked().len(), 2);
            assert!(!going.more_can_begin(), "with none at work, no tab comes back");
        });
    });
}

#[test]
fn a_part_has_the_task_of_the_run_without_its_way_through_it() {
    let room = room("crew-task", 2, &[NORTH, SOUTH]);
    let mut lead = Task::new("Ask each shop");
    lead.done_when = "all are asked".into();
    lead.start_url = Some("https://list.example/".into());
    lead.language = "Korean".into();
    lead.show_screen = true;
    let line = || vec!["for the whole".to_owned()];
    (lead.requirements, lead.approach, lead.watch_out) = (line(), line(), line());
    lead.milestones = vec![Milestone { title: "Find the shops".into(), done_when: "all are found".into(), by: By::Browser }];
    let other = Tool { id: "clock".into(), ..super::super::tool(2) };
    lead.tools = vec![super::super::tool(2), other];
    room.with_lead(lead, |going| {
        let task = going.task(1);
        assert_eq!((task.goal.as_str(), task.done_when.as_str(), task.start_url.as_deref(), task.language.as_str()), ("Ask B", "for the part \"B\" alone, whatever becomes of the others: the price is read", Some(SOUTH), "Korean"));
        assert_eq!(task.whole, Some(Whole { request: "Ask each shop".into(), shared: "Ask for the price.".into(), tell: vec!["price".into()] }));
        assert!([&task.requirements, &task.approach, &task.watch_out].iter().all(|lines| lines.is_empty()), "{task:?}");
        assert!(task.milestones.is_empty() && !task.show_screen);
        assert_eq!(task.tools.iter().map(|tool| tool.id.as_str()).collect::<Vec<_>>(), ["clock"], "a part gives out none of its own");
    });
}

#[test]
fn the_person_hears_of_a_part_what_is_theirs_to_know() {
    let room = room("crew-told", 2, &[NORTH, NORTH]);
    room.with(|mut going| {
        let _one = at_work(&mut going, 0);
        let _two = at_work(&mut going, 1);
        for at in 0..2 {
            hears(&mut going, at, Told::Action("Reads the page".into()));
        }
        room.told();
        let proposal = || Told::Proposals(vec![Proposal { title: "Shoe size".into(), text: "42".into(), ..Proposal::default() }]);
        let file = || Told::File(MadeFile { name: "price.png".into(), ..MadeFile::default() });
        let picture = || Told::Picture("map.png".into());
        for told in [proposal(), file(), picture(), Told::Status(Some("Thinks".into())), Told::Fact("Is it?".into()), proposal()] {
            hears(&mut going, 0, told);
        }
        hears(&mut going, 1, proposal());
        assert_eq!(room.told(), [proposal(), file(), picture()], "what two parts would have them keep is offered once");
        hears(&mut going, 1, Told::Progress("\n  Opens the shop's page\nand waits".into()));
        let Some(Told::Piece(PieceId { crew: 1, piece: 2 }, piece)) = room.told().pop() else { panic!("the part's line") };
        assert_eq!(piece.said, "Opens the shop's page");
        // The same line again is no news.
        hears(&mut going, 1, Told::Progress("Opens the shop's page".into()));
        assert_eq!(room.told(), []);
    });
}

#[test]
fn a_part_with_something_ready_for_their_leave_waits_for_that_and_for_no_word() {
    let room = room("crew-leave", 2, &[NORTH, NORTH]);
    room.with(|mut going| {
        let _lines = [at_work(&mut going, 0), at_work(&mut going, 1)];
        hears(&mut going, 0, Told::Question(leave("q1")));
        for at in 0..2 {
            hears(&mut going, at, Told::Paused("It is ready to be paid.\nLook at it.".into()));
        }
        assert_eq!([0, 1].map(|at| going.parts[at].waits.clone().unwrap()), [Wait::Answer, Wait::Word("It is ready to be paid.\nLook at it.".into())]);
        let pieces = [0, 1].map(|at| going.parts[at].piece.clone());
        assert_eq!(pieces.each_ref().map(|piece| (piece.state, piece.waits)), [(PieceState::NeedsPerson, false), (PieceState::NeedsPerson, true)]);
        assert_eq!(pieces.each_ref().map(|piece| piece.said.as_str()), ["A: May I pay 12 €?", "It is ready to be paid."]);
        hears(&mut going, 0, Told::Resumed);
        assert_eq!((going.parts[0].piece.state, going.parts[0].waits.clone()), (PieceState::Working, None));
    });
}

#[test]
fn what_the_person_did_on_a_site_is_told_to_its_other_tabs_that_wait_for_the_same() {
    let room = room("crew-site", 5, &[NORTH, "https://www.north.example/two", SOUTH, NORTH, NORTH]);
    room.with(|mut going| {
        let lines: Vec<_> = (0..5).map(|at| at_work(&mut going, at)).collect();
        // The fourth asks something, and the fifth is at work.
        let all_wait = |going: &mut Going<'_>| {
            for at in 0..3 {
                hears(going, at, Told::Paused("Sign in".into()));
            }
            hears(going, 3, Told::Question(question("q1", "Blue or red?")));
            hears(going, 3, Told::Awaiting("q1".into()));
        };
        // Said to it while it was at work: that is not what it goes on for later.
        going.say(0, message("Look at the first floor."));
        assert_eq!(lines[0].try_recv(), Ok(message("Look at the first floor.")));
        all_wait(&mut going);
        hears(&mut going, 0, Told::Resumed);
        assert!(matches!(lines[1].try_recv(), Ok(RunCommand::Message { text }) if text.contains("in another tab of this site")), "the other tab of the site");
        assert!(nothing(&lines[0]) && nothing(&lines[2]) && nothing(&lines[3]) && nothing(&lines[4]), "no other site, and none that waits for something else");
        // The one that was told so goes on, and tells no one again.
        hears(&mut going, 0, Told::Paused("Sign in".into()));
        hears(&mut going, 1, Told::Resumed);
        assert!(nothing(&lines[0]));
        // Neither does one that goes on at the person's word, nor one that was answered.
        all_wait(&mut going);
        going.say(0, RunCommand::Continue);
        hears(&mut going, 0, Told::Resumed);
        hears(&mut going, 3, Told::Resumed);
        assert!(nothing(&lines[1]) && nothing(&lines[2]));
        assert_eq!(going.parts[0].piece.state, PieceState::Working);
    });
}

#[test]
fn what_an_ended_part_asked_is_waited_for_no_longer() {
    let room = room("crew-over", 2, &[NORTH, NORTH]);
    room.with(|mut going| {
        let _line = at_work(&mut going, 0);
        hears(&mut going, 0, Told::Question(leave("q1")));
        assert!(going.asks.waits_for_leave(0));
        room.over(&mut going, 0, PieceState::NeedsPerson);
        assert!(!going.asks.waits_for_leave(0) && !going.parts[0].live);
        let piece = &going.parts[0].piece;
        assert_eq!((piece.said.as_str(), piece.page.as_str(), piece.state), ("It ended.", "https://north.example/end", PieceState::NeedsPerson));
        let ended = going.end().unwrap();
        assert_eq!(ended.came.iter().map(|came| came.state).collect::<Vec<_>>(), [PieceState::NeedsPerson, PieceState::Left]);
    });
}

#[test]
fn so_many_undone_one_after_another_end_the_rest() {
    let room = room("crew-undone", 1, &[NORTH; 20]);
    room.with(|mut going| {
        let mut at = 0;
        let mut ends = |going: &mut Going<'_>, state| {
            let _line = at_work(going, at);
            room.over(going, at, state);
            at += 1;
            going.closed.is_some()
        };
        use PieceState::{Done, Failed, NeedsPerson};
        assert!(![Failed, Failed, NeedsPerson].map(|state| ends(&mut going, state)).contains(&true), "two are not yet all of them");
        assert!(!ends(&mut going, Done), "one that is done shows that it can be done");
        assert_eq!([Failed; 5].map(|state| ends(&mut going, state)), [false, false, false, false, true]);
        assert!(going.closed.as_ref().unwrap().starts_with("the last 5 that ended were not done."), "{:?}", going.closed);
    });
    room.with(|mut going| {
        for at in 0..3 {
            let _line = at_work(&mut going, at);
            assert!(going.closed.is_none());
            room.over(&mut going, at, PieceState::Failed);
        }
        assert!(going.closed.is_some(), "with none done, three are enough");
    });
}

#[test]
fn what_the_person_says_reaches_those_it_is_for() {
    let room = room("crew-words", 3, &[NORTH, NORTH, NORTH, NORTH]);
    room.with(|mut going| {
        let lines = [0, 1, 2].map(|at| at_work(&mut going, at));
        hears(&mut going, 0, Told::Paused("Sign in".into()));
        hears(&mut going, 1, Told::Question(question("q1", "Blue or red?")));
        hears(&mut going, 1, Told::Awaiting("q1".into()));
        let long_ago = Instant::now().checked_sub(PATIENCE * 2).unwrap();
        going.moved = long_ago;
        room.says(RunCommand::Continue);
        going.hear_the_person();
        assert!(going.moved > long_ago, "they are there");
        assert_eq!(lines[0].try_recv(), Ok(RunCommand::Continue));
        assert!(nothing(&lines[1]) && nothing(&lines[2]), "a question is not answered by it");
        // Words while a part waits are an answer to it, in their own words; the others hear that they are for all.
        room.says(message("Take the blue one"));
        going.hear_the_person();
        for line in &lines[..2] {
            assert_eq!(line.try_recv(), Ok(message("Take the blue one")));
        }
        assert!(matches!(lines[2].try_recv(), Ok(RunCommand::Message { text }) if text.starts_with("The person wrote this to all") && text.ends_with(": Take the blue one")));
        assert!(going.closed.is_none(), "the rest may begin: it was an answer");
        assert_eq!(going.crews.inbox.try_recv(), Ok(message("Take the blue one")), "the run reads it once this is over");
        for at in 0..2 {
            hears(&mut going, at, Told::Resumed);
        }
        room.says(message("Only on Sundays"));
        going.hear_the_person();
        assert!(going.closed.as_ref().is_some_and(|why| why.starts_with("the person wrote something meanwhile")) && !going.more_can_begin());
    });
}

#[test]
fn with_nobody_on_the_line_those_that_wait_are_let_go_once_nothing_else_moves() {
    let mut room = room("crew-nobody", 2, &[NORTH, NORTH]);
    room.person = None;
    room.with(|mut going| {
        let (one, two) = (at_work(&mut going, 0), at_work(&mut going, 1));
        hears(&mut going, 0, Told::Paused("Sign in".into()));
        going.hear_the_person();
        assert!(nothing(&one), "the other still works, and may help it on");
        hears(&mut going, 1, Told::Paused("Sign in".into()));
        going.hear_the_person();
        assert!(let_go(&one) && let_go(&two));
    });
}

#[test]
fn that_all_wait_is_told_with_what_is_to_be_done_and_that_they_go_on() {
    let room = room("crew-pause", 1, &[NORTH, NORTH, NORTH]);
    let wait_told = |going: &mut Going<'_>| {
        going.wait_for_the_person();
        going.show_how_it_stands();
        room.told().into_iter().filter(|told| !matches!(told, Told::Piece(..) | Told::Question(_))).collect::<Vec<_>>()
    };
    let status = |text: &str| Told::Status(Some(text.into()));
    room.with(|mut going| {
        let _one = at_work(&mut going, 0);
        assert_eq!(wait_told(&mut going), [status("0 of 3 done · 1 at work")]);
        hears(&mut going, 0, Told::Question(question("q1", "Blue or red?")));
        hears(&mut going, 0, Told::Awaiting("q1".into()));
        assert_eq!(wait_told(&mut going), [status("0 of 3 done · 0 at work")], "another can begin in its place");
        let _two = at_work(&mut going, 1);
        assert_eq!(wait_told(&mut going), [status("0 of 3 done · 1 at work")], "and works");
        hears(&mut going, 1, Told::Paused("Sign in.".into()));
        assert_eq!(wait_told(&mut going), [Told::Paused("B: Sign in.".into())], "two tabs are open for one that is carried");
        assert_eq!(wait_told(&mut going), [], "told once");
        hears(&mut going, 1, Told::Resumed);
        assert_eq!(wait_told(&mut going), [Told::Resumed, status("0 of 3 done · 1 at work")]);
        room.over(&mut going, 1, PieceState::Done);
        let _three = at_work(&mut going, 2);
        hears(&mut going, 2, Told::Question(question("q1", "Small or large?")));
        hears(&mut going, 2, Told::Awaiting("q1".into()));
        assert_eq!(wait_told(&mut going), [Told::Awaiting("1.1.q1".into())], "with only questions open, the first of them");
        // It ends while they are waited for.
        going.end();
        let end: Vec<_> = room.told().into_iter().filter(|told| !matches!(told, Told::Piece(..))).collect();
        assert_eq!(end, [Told::Resumed, Told::Status(None)]);
    });
}

#[test]
fn they_are_waited_for_so_long_and_for_their_leave_without_end() {
    let room = room("crew-patience", 2, &[NORTH; 6]);
    for asks_leave in [false, true] {
        room.with(|mut going| {
            let lines: Vec<_> = (0..4).map(|at| at_work(&mut going, at)).collect();
            if asks_leave {
                hears(&mut going, 0, Told::Question(leave("q1")));
            }
            for at in 0..4 {
                hears(&mut going, at, Told::Paused("Look at it.".into()));
            }
            going.wait_for_the_person();
            assert!(lines.iter().all(nothing));
            going.moved = Instant::now().checked_sub(PATIENCE * 2).unwrap();
            going.wait_for_the_person();
            assert_eq!(lines.iter().map(let_go).collect::<Vec<_>>(), [!asks_leave; 4]);
            assert_eq!(going.closed.as_deref().map(|why| why.contains("need the person, who did not come")), (!asks_leave).then_some(true));
        });
    }
}
