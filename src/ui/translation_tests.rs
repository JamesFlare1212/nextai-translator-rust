use super::*;
use crate::ui::{interaction_tests::open, updates::State};

#[test]
fn streaming_wakes_on_first_delta_and_batches_retry_replacement() {
    let mut w = open();
    let (tx, rx) = async_channel::bounded(STREAM_CAPACITY);
    w.run(move |app| {
        app.status.set(Status::Running);
        app.listen(watch::channel(false).0, rx);
    });
    w.pause_clock().unwrap();
    tx.try_send(Message::Delta("first".into())).unwrap();
    w.wait_for("first").unwrap();
    for update in [
        Message::Retrying,
        Message::Replace("new".into()),
        Message::Delta(" answer".into()),
        Message::Finished(Ok(())),
    ] {
        tx.try_send(update).unwrap();
    }
    assert_eq!(w.run(|app| app.output.get()), "first");
    w.run_for(STREAM_FRAME).unwrap();
    w.wait_for("new answer").unwrap();
    w.wait_for("retry").unwrap();
    assert!(w.run(|app| app.status.get() == Status::Done && app.translation.with(|t| t.is_none())));
}

#[test]
fn retrying_translation_can_be_stopped_or_replaced() {
    for stop in [false, true] {
        let mut w = open();
        w.run(|app| {
            app.status.set(Status::Running);
            app.update
                .state
                .set(State::Ready(crate::updater::test_update()));
            app.apply_batch([Message::Delta("first".into()), Message::Retrying].into_iter());
        });
        w.wait_for("停止").unwrap();
        w.wait_for("正在自动重试").unwrap();
        assert!(!w.screen().matches("retry").unwrap());
        w.press("copy-target").unwrap();
        assert_eq!(w.screen().clipboard(), Some("first"));
        w.press("settings").unwrap();
        w.wait_for("software-update").unwrap();
        assert!(!w.screen().enabled("software-update").unwrap());
        w.press("back").unwrap();
        w.wait_for("translate").unwrap();
        if stop {
            w.press("translate").unwrap();
            w.wait_for("已停止").unwrap();
        } else {
            w.run(|app| app.apply_batch(std::iter::once(Message::Replace("new answer".into()))));
            w.wait_for("正在翻译").unwrap();
            w.press("copy-target").unwrap();
            assert_eq!(w.screen().clipboard(), Some("new answer"));
            w.run(|app| {
                app.apply_batch(std::iter::once(Message::Finished(Err(
                    "stream interrupted".into(),
                ))))
            });
            w.wait_for("stream interrupted").unwrap();
        }
        w.wait_for("retry").unwrap();
    }
}

#[test]
fn cancelling_full_inbox_closes_sender_and_discards_stale_completion() {
    let mut w = open();
    let (tx, rx) = async_channel::bounded(2);
    let (stop, cancelled) = watch::channel(false);
    let (new_tx, new_rx) = async_channel::bounded(2);
    let sender = tx.clone();
    let (full, stopped) = w.run(move |app| {
        app.status.set(Status::Running);
        app.listen(stop, rx);
        sender.try_send(Message::Delta("stale".into())).unwrap();
        sender.try_send(Message::Finished(Ok(()))).unwrap();
        let full = sender.is_full();
        app.stop();
        let stopped = app.status.get() == Status::Stopped;
        app.status.set(Status::Running);
        app.listen(watch::channel(false).0, new_rx);
        (full, stopped)
    });
    assert!(full && stopped && *cancelled.borrow());
    assert!(tx.try_send(Message::Retrying).unwrap_err().is_closed());
    new_tx.try_send(Message::Delta("current".into())).unwrap();
    w.wait_for("current").unwrap();
    assert!(w.run(|app| app.output.get() == "current" && app.status.get() == Status::Running));
}
