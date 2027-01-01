use super::*;
use crate::geometry::pt;

fn refine(
    mut roots: Vec<Node>,
    cursor: Pt,
    query: impl FnOnce(Regions, Instant, mpsc::Sender<Regions>) + Send + 'static,
) -> Vec<Node> {
    if let Some(task) = begin(&roots, cursor, query) {
        let panes = task.wait();
        for root in &mut roots {
            root.attach(&panes);
        }
    }
    roots
}

#[test]
fn a_late_waiter_still_receives_the_completed_ui_regions() {
    let (tx, rx) = mpsc::channel();
    let expected = vec![(3, rect(0, 0, 20, 16))];
    tx.send(expected.clone()).unwrap();
    let task = PendingPanes {
        deadline: Instant::now() - Duration::from_millis(1),
        rx,
    };
    assert_eq!(task.wait(), expected);
}

#[test]
fn unpositioned_uia_containers_pass_down_the_parent_clip() {
    let parent = rect(-440, -200, -140, 300);
    for unset in [Rect::default(), rect(-1, -3, -1, 10), rect(1, 0, 45, 0)] {
        assert_eq!(child_clip(parent, unset), Some(parent));
    }
    assert_eq!(
        child_clip(parent, rect(-156, -250, 140, -184)),
        Some(rect(-156, -200, -140, -184))
    );
    assert_eq!(child_clip(parent, rect(-155, -250, 140, -184)), None);
    assert_eq!(child_clip(parent, rect(0, -200, 42, 200)), None);
}

#[test]
fn slow_provider_is_bounded_and_only_one_worker_is_admitted() {
    let node = |id, bounds| Node {
        id,
        bounds,
        ..Default::default()
    };
    let mut a = node(1, rect(0, 0, 150, 120));
    a.region = Some(vec![rect(0, 0, 70, 120)]);
    let b = node(2, rect(10, 10, 145, 110));
    let covered = node(3, rect(20, 20, 100, 80));
    let small = node(4, rect(140, 20, 155, 100));
    let c = node(5, rect(-300, -40, -80, 200));
    let src = vec![a, b, covered, small, c];
    let cursor = pt(-121, 31);
    let (hold, wait) = mpsc::channel();
    let (posted, observe) = mpsc::channel();
    let start = Instant::now();
    let first = refine(src.clone(), cursor, move |targets, until, tx| {
        posted.send((targets, until)).unwrap();
        let _ = wait.recv_timeout(Duration::from_secs(5));
        let _ = tx.send(vec![(5, rect(-189, 0, -119, 37))]);
    });
    let elapsed = start.elapsed();
    let (targets, until) = observe.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(
        targets.iter().map(|&(id, _)| id).collect::<Vec<_>>(),
        [5, 1, 2]
    );
    assert_eq!(UIA_BUDGET, Duration::from_millis(65));
    assert!(until >= start + UIA_BUDGET);
    assert!(
        elapsed >= UIA_BUDGET && elapsed < Duration::from_secs(1),
        "{elapsed:?}"
    );
    assert!(first[4].panes.is_empty());
    let (new_tx, new_rx) = mpsc::channel();
    let second = refine(src.clone(), cursor, move |_, _, _| new_tx.send(()).unwrap());
    assert!(second[4].panes.is_empty());
    assert!(new_rx.recv().is_err());
    hold.send(()).unwrap();
    let poll = Instant::now();
    while AUTOMATION.load(Ordering::Acquire) {
        assert!(poll.elapsed() < Duration::from_secs(2));
        std::thread::yield_now();
    }
    assert!(first[4].panes.is_empty());
    let third = refine(src, cursor, |_, _, tx| {
        tx.send(vec![(1, rect(0, 0, 73, 80)), (5, rect(-187, 14, -45, 60))])
            .unwrap();
        tx.send(vec![
            (5, rect(-187, 14, -45, 60)),
            (5, rect(-132, 31, -116, 42)),
        ])
        .unwrap();
    });
    assert_eq!(third[0].panes, [rect(0, 0, 73, 80)]);
    assert_eq!(third[4].panes, [rect(-187, 14, -80, 60)]);
    assert_eq!(
        crate::snap::at(&third, cursor).unwrap().bounds,
        third[4].panes[0]
    );
}
