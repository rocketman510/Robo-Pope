use crate::app::message_indexer::{BoundaryDecision, IndexBoundary};

fn observe(batches: &[&[bool]]) -> BoundaryDecision {
    let mut boundary = IndexBoundary::default();
    let mut decision = BoundaryDecision::Continue;

    for batch in batches {
        decision = boundary.observe_batch(batch);
        if decision == BoundaryDecision::Stop {
            break;
        }
    }

    decision
}

#[test]
fn empty_batch_does_not_claim_a_boundary() {
    assert_eq!(observe(&[&[]]), BoundaryDecision::Continue);
}

#[test]
fn a_channel_with_no_existing_messages_must_be_scanned_to_history_end() {
    assert_eq!(
        observe(&[&[false, false, false], &[false, false]]),
        BoundaryDecision::Continue,
    );
}

#[test]
fn a_clean_looking_boundary_requires_one_older_confirmation_batch() {
    // Discord returns newest first, so this is the reverse of:
    // indexed, indexed, indexed, not indexed, not indexed.
    let mut boundary = IndexBoundary::default();
    assert_eq!(
        boundary.observe_batch(&[false, false, true, true, true]),
        BoundaryDecision::Continue,
    );
    assert_eq!(
        boundary.observe_batch(&[true; 100]),
        BoundaryDecision::Stop,
    );
}

#[test]
fn a_fully_indexed_first_batch_still_requires_an_older_confirmation_batch() {
    let mut boundary = IndexBoundary::default();
    assert_eq!(
        boundary.observe_batch(&[true; 100]),
        BoundaryDecision::Continue,
    );
    assert_eq!(
        boundary.observe_batch(&[true; 100]),
        BoundaryDecision::Stop,
    );
}

#[test]
fn live_newest_message_cannot_hide_older_unindexed_messages() {
    // A live event inserted the newest message before the historical scan.
    // Chronologically this is: unindexed, unindexed, indexed.
    assert_eq!(
        observe(&[&[true, false, false]]),
        BoundaryDecision::Continue,
    );
}

#[test]
fn discontinuity_inside_a_batch_requires_an_older_confirmation_batch() {
    // Newest to oldest: unindexed, indexed, unindexed.
    assert_eq!(
        observe(&[&[false, true, false]]),
        BoundaryDecision::Continue,
    );
}

#[test]
fn discontinuity_spanning_two_batches_is_not_missed() {
    let mut boundary = IndexBoundary::default();

    // Newest page contains an indexed message at its older edge.
    assert_eq!(
        boundary.observe_batch(&[false, true, true]),
        BoundaryDecision::Continue,
    );

    // The next page is older. Its unindexed newest message makes the
    // combined sequence discontinuous across the page boundary.
    assert_eq!(
        boundary.observe_batch(&[false, false, true]),
        BoundaryDecision::Continue,
    );

    // A complete older run of existing records confirms the boundary.
    assert_eq!(
        boundary.observe_batch(&[true; 100]),
        BoundaryDecision::Stop,
    );
}

#[test]
fn after_a_discontinuity_a_mixed_batch_is_not_enough_to_stop() {
    let mut boundary = IndexBoundary::default();

    assert_eq!(
        boundary.observe_batch(&[false, true, false]),
        BoundaryDecision::Continue,
    );
    assert_eq!(
        boundary.observe_batch(&[true, true, false, true]),
        BoundaryDecision::Continue,
    );
    assert_eq!(
        boundary.observe_batch(&[true; 100]),
        BoundaryDecision::Stop,
    );
}

#[test]
fn clean_boundary_can_be_completed_by_an_older_confirmation_batch() {
    let mut boundary = IndexBoundary::default();

    assert_eq!(
        boundary.observe_batch(&[false, false, false]),
        BoundaryDecision::Continue,
    );
    assert_eq!(
        boundary.observe_batch(&[true, true, true]),
        BoundaryDecision::Continue,
    );
    assert_eq!(
        boundary.observe_batch(&[true; 100]),
        BoundaryDecision::Stop,
    );
}

#[test]
fn a_discontinuity_does_not_become_valid_just_because_a_new_page_was_fetched() {
    let mut boundary = IndexBoundary::default();

    assert_eq!(
        boundary.observe_batch(&[true, false, false]),
        BoundaryDecision::Continue,
    );
    assert_eq!(
        boundary.observe_batch(&[false, true, false]),
        BoundaryDecision::Continue,
    );
}

#[test]
fn a_patchy_older_page_invalidates_a_previously_clean_looking_boundary() {
    let mut boundary = IndexBoundary::default();

    assert_eq!(
        boundary.observe_batch(&[false, false, true, true]),
        BoundaryDecision::Continue,
    );
    // This older page reveals a gap across the page boundary.
    assert_eq!(
        boundary.observe_batch(&[false, true, true]),
        BoundaryDecision::Continue,
    );
    // The indexer can stop only after a later, wholly indexed older page.
    assert_eq!(
        boundary.observe_batch(&[true; 100]),
        BoundaryDecision::Stop,
    );
}
