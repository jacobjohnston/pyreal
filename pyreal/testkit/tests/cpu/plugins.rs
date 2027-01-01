//! Plugins: the spec's Core and UI conformance cases, each run by this client's driver over a
//! replayed recording, a scripted world or frames alone, with no data file, and the plugin audit's
//! answer with plugins loaded.
//!
//! A case is a folder under `docs/plugins/conformance/<profile>/`: a test plugin and the
//! `expect.toml` it is checked against (see `pyreal_testkit::conformance`). A scenario runs its
//! cases and asserts its row once every case held.

use pyreal_client_net::client_session::SessionEvent;
use pyreal_client_runtime::frame_hook::{audit_reply, AuditReply, FrameHook};
use pyreal_plugin_host::{Package, PluginHook};
use pyreal_protocol::admin::{AdminQueryPlugin, AdminQueryPluginList};
use pyreal_testkit::claims::note_asserted;
use pyreal_testkit::conformance::{assert_case, CASES_DIR};
use pyreal_testkit::plugins::{read_package, PluginRun};

/// Where the automation keeps its files in a scratch settings folder.
pub(crate) mod suite;

/// Routes run smoothly, and what a movement leaves held for the next.
pub(crate) mod routes;

/// Scripts written for UtilityBelt's scripting, through the host's library of its script API.
pub(crate) mod ubscript;

/// Crafting for plugins: the world's recipe answers and the server's craft questions.
pub(crate) mod crafting;

/// The server's Yes/No questions after a plugin's own give or use.
pub(crate) mod questions;

/// The Mag-Tools and UtilityBelt words typed.
mod typed_words;

/// `nav.move_along` heard point by point, and stopped from a point's handler.
pub(crate) mod move_along;

/// The player's items as plugins read them, frame by frame.
pub(crate) mod inventory_reads;

/// What plugins got with API 0.17.
mod api17;

/// What plugins got with API 0.18.
mod api18;

/// The automation engine in the client: its requests, the player's input, its log and Auto-Buff.
pub(crate) mod automation;
/// What the Automation window sets, kept over a relog.
mod automation_kept;
/// The automation status: told to a world that agreed to it, on change, never to others.
pub(crate) mod automation_status;
/// Characters and worlds switched at random moments of a run.
mod automation_switching;
/// The Clients list on the local peers: four clients, one gone, one refused, and its buttons.
pub(crate) mod clients;
/// Follow and Assist, its local peers, and the control lease from Luau and `.met` metas.
pub(crate) mod follow;
/// Imported metas: disabled rules, bots' command lines and RynthAi's own conditions.
mod metas;
/// Recall On Death and Recall When Low On Components.
mod recall;

/// Auto-Heal in the client: kits, potions, food and heal spells as the character can use them.
pub(crate) mod auto_heal;
/// The Components tab and the bots reading one character's components and burn figures.
pub(crate) mod components;

/// Auto-Loot and Auto-Sell in the client: kills by id, the profile and marks, the vendor trip.
pub(crate) mod auto_combat;
pub(crate) mod auto_loot;
/// AutoVendor in the client: off, Test Mode, a run, and beside Auto-Sell.
mod auto_vendor;

/// Keep Hunting While I Am Away in the client: deaths recovered from by the client's journeys,
/// the corpse, the hard stops and an unattended hour read back as its report.
pub(crate) mod hunting;
pub(crate) mod keep_hunting;

/// The weakness tables in the client: Pyreal's and a world's own, learned rows, the tooltip's row.
pub(crate) mod weakness;

/// AutoTrade in the client: a partner's window opens, the profile's items go in, accepts.
mod autotrade;

pyreal_testkit::scenarios! {
    scenario_a_click_loots_a_corpse_one_awaited_request_at_a_time => a_click_loots_a_corpse_one_awaited_request_at_a_time ["plugins.actions.a-click-loots-a-corpse-one-awaited-request-at-a-time"],
    scenario_a_trade_and_a_salvage_end_at_the_servers_word => a_trade_and_a_salvage_end_at_the_servers_word ["plugins.actions.a-trade-and-a-salvage-end-at-the-servers-word"],
    scenario_a_teleport_notice_leaves_a_use_to_its_own_answer => a_teleport_notice_leaves_a_use_to_its_own_answer ["plugins.actions.a-teleport-notice-leaves-a-use-to-its-own-answer"],
    scenario_a_refusal_of_something_the_character_said_settles_no_action => a_refusal_of_something_the_character_said_settles_no_action ["plugins.actions.a-refusal-of-something-the-character-said-settles-no-action"],
    scenario_a_refusal_of_the_action_itself_fails_it_with_its_reason => a_refusal_of_the_action_itself_fails_it_with_its_reason ["plugins.actions.a-refusal-of-the-action-itself-fails-it-with-its-reason"],
    scenario_a_cast_the_server_refuses_in_words_fails_with_them => a_cast_the_server_refuses_in_words_fails_with_them ["plugins.actions.a-cast-the-server-refuses-in-words-fails-with-them"],
    scenario_a_cast_behind_one_refused_after_its_words_waits_for_the_servers_second_end => a_cast_behind_one_refused_after_its_words_waits_for_the_servers_second_end ["plugins.actions.a-cast-behind-one-refused-after-its-words-waits-for-the-servers-second-end"],
    scenario_a_friend_add_of_a_name_no_character_has_fails_with_the_servers_words => a_friend_add_of_a_name_no_character_has_fails_with_the_servers_words ["plugins.actions.a-friend-add-of-a-name-no-character-has-fails-with-the-servers-words"],
    scenario_a_fellowship_recruit_the_client_would_not_send_fails_naming_the_check_that_stopped_it => a_fellowship_recruit_the_client_would_not_send_fails_naming_the_check_that_stopped_it ["plugins.actions.a-fellowship-recruit-the-client-would-not-send-fails-naming-the-check-that-stopped-it"],
    scenario_a_fellowship_leadership_the_client_would_not_send_fails_naming_the_check_that_stopped_it => a_fellowship_leadership_the_client_would_not_send_fails_naming_the_check_that_stopped_it ["plugins.actions.a-fellowship-leadership-the-client-would-not-send-fails-naming-the-check-that-stopped-it"],
    scenario_an_item_used_on_a_target_sends_one_use_with_target_and_a_wielded_caster_stays_in_hand => an_item_used_on_a_target_sends_one_use_with_target_and_a_wielded_caster_stays_in_hand ["plugins.actions.an-item-used-on-a-target-sends-one-use-with-target-and-a-wielded-caster-stays-in-hand"],
    scenario_an_appraisal_settles_its_promise_with_what_it_told => an_appraisal_settles_its_promise_with_what_it_told ["plugins.actions.an-appraisal-settles-its-promise-with-what-it-told"],
    scenario_without_a_gesture_an_action_needs_its_domain_and_the_worlds_leave => without_a_gesture_an_action_needs_its_domain_and_the_worlds_leave ["plugins.actions.without-a-gesture-an-action-needs-its-domain-and-the-worlds-leave"],
    scenario_the_audit_names_each_loaded_plugin_and_the_permissions_its_manifest_names => the_audit_names_each_loaded_plugin_and_the_permissions_its_manifest_names ["plugins.audit.the-audit-names-each-loaded-plugin-and-the-permissions-its-manifest-names"],
    scenario_a_plugin_hears_each_line_and_prints_its_own_locally => a_plugin_hears_each_line_and_prints_its_own_locally ["plugins.chat.a-plugin-hears-each-line-and-prints-its-own-locally"],
    scenario_a_plugins_own_line_is_never_taken_for_a_command => a_plugins_own_line_is_never_taken_for_a_command ["plugins.chat.a-plugins-own-line-is-never-taken-for-a-command"],
    scenario_a_plugin_hides_incoming_lines => a_plugin_hides_incoming_lines ["plugins.chat.a-plugin-hides-incoming-lines"],
    scenario_a_line_reaches_a_plugin_as_the_player_reads_it => a_line_reaches_a_plugin_as_the_player_reads_it ["plugins.chat.a-line-reaches-a-plugin-as-the-player-reads-it"],
    scenario_a_claimed_command_reaches_its_plugin_and_the_clients_own_win => a_claimed_command_reaches_its_plugin_and_the_clients_own_win ["plugins.commands.a-claimed-command-reaches-its-plugin-and-the-clients-own-win"],
    scenario_state_changes_arrive_in_the_order_the_client_applied_them => state_changes_arrive_in_the_order_the_client_applied_them ["plugins.events.state-changes-arrive-in-the-order-the-client-applied-them"],
    scenario_a_failing_or_runaway_plugin_is_suspended => a_failing_or_runaway_plugin_is_suspended ["plugins.faults.a-failing-or-runaway-plugin-is-suspended-and-the-client-carries-on"],
    scenario_a_found_plugin_is_listed_off_until_the_player_ticks_it => a_found_plugin_is_listed_off_until_the_player_ticks_it ["plugins.load.a-found-plugin-is-listed-off-until-the-player-ticks-it"],
    scenario_a_plugin_that_needs_what_the_host_lacks_is_refused => a_plugin_that_needs_what_the_host_lacks_is_refused ["plugins.load.a-plugin-that-needs-what-the-host-lacks-is-refused-with-the-reason"],
    scenario_a_plugin_reaches_nothing_but_its_package_and_the_host => a_plugin_reaches_nothing_but_its_package_and_the_host ["plugins.sandbox.a-plugin-reaches-nothing-but-its-package-and-the-host"],
    scenario_the_character_store_opens_at_login_and_keeps_plain_values => the_character_store_opens_at_login_and_keeps_plain_values ["plugins.store.the-character-store-opens-at-login-and-keeps-plain-values"],
    scenario_the_global_world_and_character_stores_keep_values_within_their_quota => the_global_world_and_character_stores_keep_values_within_their_quota ["plugins.store.the-global-world-and-character-stores-keep-values-within-their-quota"],
    scenario_timers_and_sleeping_tasks_run_on_the_frame_clock => timers_and_sleeping_tasks_run_on_the_frame_clock ["plugins.tasks.timers-and-sleeping-tasks-run-on-the-frame-clock"],
    scenario_a_declared_window_takes_clicks_and_changes => a_declared_window_takes_clicks_and_changes ["plugins.ui.a-declared-window-takes-clicks-and-changes"],
    scenario_tabs_a_number_and_a_choice_take_the_players_changes => tabs_a_number_and_a_choice_take_the_players_changes ["plugins.ui.tabs-a-number-and-a-choice-take-the-players-changes"],
    scenario_the_plugin_bar_shows_each_plugin_and_toggles_its_main_window => the_plugin_bar_shows_each_plugin_and_toggles_its_main_window ["plugins.ui.the-plugin-bar-shows-each-plugin-and-toggles-its-main-window"],
    scenario_a_resizable_window_takes_the_players_size_within_its_bounds => a_resizable_window_takes_the_players_size_within_its_bounds ["plugins.ui.a-resizable-window-takes-the-players-size-within-its-bounds"],
    scenario_a_window_with_a_minimize_button_rolls_up_and_back => a_window_with_a_minimize_button_rolls_up_and_back ["plugins.ui.a-window-with-a-minimize-button-rolls-up-and-back"],
    scenario_a_node_stretches_across_its_container_unless_it_keeps_its_own_size => a_node_stretches_across_its_container_unless_it_keeps_its_own_size ["plugins.ui.a-node-stretches-across-its-container-unless-it-keeps-its-own-size"],
    scenario_growing_nodes_share_the_room_left_in_proportion_within_their_bounds => growing_nodes_share_the_room_left_in_proportion_within_their_bounds ["plugins.ui.growing-nodes-share-the-room-left-in-proportion-within-their-bounds"],
    scenario_where_nothing_says_the_last_list_or_text_box_grows => where_nothing_says_the_last_list_or_text_box_grows ["plugins.ui.where-nothing-says-the-last-list-or-text-box-grows"],
    scenario_a_lists_columns_are_fixed_or_share_its_width => a_lists_columns_are_fixed_or_share_its_width ["plugins.ui.a-lists-columns-are-fixed-or-share-its-width"],
    scenario_a_window_shorter_than_its_nodes_scrolls_through_them => a_window_shorter_than_its_nodes_scrolls_through_them ["plugins.ui.a-window-shorter-than-its-nodes-scrolls-through-them"],
    scenario_with_tabs_only_the_pages_content_scrolls => with_tabs_only_the_pages_content_scrolls ["plugins.ui.with-tabs-only-the-pages-content-scrolls"],
    scenario_while_the_huds_are_unlocked_a_huds_controls_take_no_input => while_the_huds_are_unlocked_a_huds_controls_take_no_input ["plugins.ui.while-the-huds-are-unlocked-a-huds-controls-take-no-input"],
    scenario_the_spell_book_is_read_whole_or_a_page_at_a_time => the_spell_book_is_read_whole_or_a_page_at_a_time ["plugins.game.the-spell-book-is-read-whole-or-a-page-at-a-time"],
    scenario_a_spell_is_found_by_its_name_known_ones_first => a_spell_is_found_by_its_name_known_ones_first ["plugins.game.a-spell-is-found-by-its-name-known-ones-first"],
    scenario_a_hud_is_kept_with_its_anchor_and_changes_like_a_window => a_hud_is_kept_with_its_anchor_and_changes_like_a_window ["plugins.ui.a-hud-is-kept-with-its-anchor-and-changes-like-a-window"],
    scenario_markers_are_kept_with_what_they_mark_and_go_when_removed_or_due => markers_are_kept_with_what_they_mark_and_go_when_removed_or_due ["plugins.overlay.markers-are-kept-with-what-they-mark-and-go-when-removed-or-due"],
    scenario_an_image_shows_a_png_from_the_package_or_one_fetched => an_image_shows_a_png_from_the_package_or_one_fetched ["plugins.ui.an-image-shows-a-png-from-the-package-or-one-fetched"],
    scenario_requests_reach_only_the_listed_domains_over_https => requests_reach_only_the_listed_domains_over_https ["plugins.net.requests-reach-only-the-listed-domains-over-https"],
    scenario_a_published_policy_sets_each_domains_rule_and_denies_the_rest => a_published_policy_sets_each_domains_rule_and_denies_the_rest ["plugins.policy.a-published-policy-sets-each-domains-rule-and-denies-the-rest"],
    scenario_a_plugin_that_names_no_permission_may_do_what_each_covers => a_plugin_that_names_no_permission_may_do_what_each_covers ["plugins.permissions.a-plugin-that-names-no-permission-may-do-what-each-covers"],
    scenario_a_world_with_no_policy_allows_every_kind_of_automation => a_world_with_no_policy_allows_every_kind_of_automation ["plugins.policy.a-world-with-no-policy-allows-every-kind-of-automation"],
    scenario_a_move_turns_toward_the_place_runs_and_stops_within_range => a_move_turns_toward_the_place_runs_and_stops_within_range ["plugins.nav.a-move-turns-toward-the-place-runs-and-stops-within-range"],
    scenario_movement_without_a_gesture_needs_its_domain_and_the_worlds_leave => movement_without_a_gesture_needs_its_domain_and_the_worlds_leave ["plugins.nav.movement-without-a-gesture-needs-its-domain-and-the-worlds-leave"],
    scenario_a_follow_holds_within_range_until_stopped => a_follow_holds_within_range_until_stopped ["plugins.nav.a-follow-holds-within-range-until-stopped"],
    scenario_a_held_motion_presses_a_movement_control_for_the_time_asked => a_held_motion_presses_a_movement_control_for_the_time_asked ["plugins.nav.a-held-motion-presses-a-movement-control-for-the-time-asked"],
    scenario_a_jump_faces_its_heading_charges_for_the_time_asked_and_leaps_the_way_held => a_jump_faces_its_heading_charges_for_the_time_asked_and_leaps_the_way_held ["plugins.nav.a-jump-faces-its-heading-charges-for-the-time-asked-and-leaps-the-way-held"],
    scenario_a_path_move_runs_through_its_points_with_the_forward_key => a_path_move_runs_through_its_points_with_the_forward_key ["plugins.nav.a-path-move-runs-through-its-points-with-the-forward-key"],
    scenario_a_move_chained_on_arrival_keeps_the_run_lock => a_move_chained_on_arrival_keeps_the_run_lock ["plugins.nav.a-move-chained-on-arrival-keeps-the-run-lock"],
    scenario_a_vtank_route_is_walked_point_by_point => a_vtank_route_is_walked_point_by_point ["plugins.nav.a-vtank-route-is-walked-point-by-point"],
    scenario_a_journey_reaches_a_dungeon_through_the_portal_that_leads_there => a_journey_reaches_a_dungeon_through_the_portal_that_leads_there ["plugins.nav.a-journey-reaches-a-dungeon-through-the-portal-that-leads-there"],
    scenario_a_refused_portal_is_learned_and_the_journey_planned_again => a_refused_portal_is_learned_and_the_journey_planned_again ["plugins.nav.a-refused-portal-is-learned-and-the-journey-planned-again"],
    scenario_a_journey_a_creature_stops_says_which_creature => a_journey_a_creature_stops_says_which_creature ["plugins.nav.a-journey-creatures-stop-says-which-and-does-not-go-back-and-forth"],
    scenario_a_plan_answers_the_journey_without_moving => a_plan_answers_the_journey_without_moving ["plugins.nav.a-plan-answers-the-journey-without-moving"],
    scenario_a_walking_route_goes_round_walls_and_through_doors_and_a_line_of_sight_stops_at_them => a_walking_route_goes_round_walls_and_through_doors_and_a_line_of_sight_stops_at_them ["plugins.nav.a-walking-route-goes-round-walls-and-through-doors-and-a-line-of-sight-stops-at-them"],
    scenario_a_journey_needs_its_domain_and_ends_when_stopped_or_interrupted => a_journey_needs_its_domain_and_ends_when_stopped_or_interrupted ["plugins.nav.a-journey-needs-its-domain-and-ends-when-stopped-or-interrupted"],
    scenario_a_journey_is_drawn_until_the_plugin_hides_it => a_journey_is_drawn_until_the_plugin_hides_it ["plugins.overlay.a-journey-is-drawn-until-the-plugin-hides-it"],
    scenario_a_plugin_is_active_only_in_the_parts_of_the_session_it_names => a_plugin_is_active_only_in_the_parts_of_the_session_it_names ["plugins.pregame.a-plugin-is-active-only-in-the-parts-of-the-session-it-names"],
    scenario_a_plugins_log_out_can_leave_a_notice_on_the_character_screen => a_plugins_log_out_can_leave_a_notice_on_the_character_screen ["plugins.pregame.a-plugins-log-out-can-leave-a-notice-on-the-character-screen"],
    scenario_a_plugin_picks_a_character_and_retries_a_refused_entry => a_plugin_picks_a_character_and_retries_a_refused_entry ["plugins.pregame.a-plugin-picks-a-character-and-retries-a-refused-entry"],
    scenario_a_world_that_denies_session_control_refuses_a_plugins_entry => a_world_that_denies_session_control_refuses_a_plugins_entry ["plugins.pregame.a-world-that-denies-session-control-refuses-a-plugins-entry"],
    scenario_a_plugin_hears_its_copies_in_the_other_clients => a_plugin_hears_its_copies_in_the_other_clients ["plugins.peers.a-plugin-hears-its-copies-in-the-other-clients"],
    scenario_a_plugin_fights_through_the_combat_controls => a_plugin_fights_through_the_combat_controls ["plugins.automation.a-plugin-fights-through-the-combat-controls"],
    scenario_a_player_killers_automation_stops_where_the_world_says => a_player_killers_automation_stops_where_the_world_says ["plugins.automation.a-player-killers-automation-stops-where-the-world-says"],
    scenario_read_parity_limits_a_search_to_the_radar_and_the_pack => read_parity_limits_a_search_to_the_radar_and_the_pack ["plugins.automation.read-parity-limits-a-search-to-the-radar-and-the-pack"],
    scenario_a_meta_runs_its_states_rules_on_a_timer => a_meta_runs_its_states_rules_on_a_timer ["plugins.automation.a-meta-runs-its-states-rules-on-a-timer"],
    scenario_portal_space_and_death_are_heard_in_order => portal_space_and_death_are_heard_in_order ["plugins.automation.portal-space-and-death-are-heard-in-order"],
    scenario_a_watchdog_moves_a_still_meta_on => a_watchdog_moves_a_still_meta_on ["plugins.automation.a-watchdog-moves-a-still-meta-on"],
    scenario_expressions_evaluate_in_vtanks_language => expressions_evaluate_in_vtanks_language ["plugins.automation.expressions-evaluate-in-vtanks-language"],
    scenario_a_vtank_meta_file_imports_and_runs_in_vtanks_order => a_vtank_meta_file_imports_and_runs_in_vtanks_order ["plugins.automation.a-vtank-meta-file-imports-and-runs-in-vtanks-order"],
    scenario_a_vtank_meta_file_read_as_data_writes_back_as_vtank_writes_it => a_vtank_meta_file_read_as_data_writes_back_as_vtank_writes_it ["plugins.automation.a-vtank-meta-file-read-as-data-writes-back-as-vtank-writes-it"],
    scenario_stopping_and_letting_go_are_always_allowed => stopping_and_letting_go_are_always_allowed ["plugins.automation.stopping-and-letting-go-are-always-allowed"],
    scenario_stopping_an_attack_cancels_it_and_fails_its_promise => stopping_an_attack_cancels_it_and_fails_its_promise ["plugins.automation.stopping-an-attack-cancels-it-and-fails-its-promise"],
    scenario_a_heal_is_its_own_domain_and_a_debuff_is_cast_once_per_target => a_heal_is_its_own_domain_and_a_debuff_is_cast_once_per_target ["plugins.automation.a-heal-is-its-own-domain-and-a-debuff-is-cast-once-per-target"],
    scenario_a_plugin_crafts_by_the_worlds_recipe_answer_and_answers_its_own_craft_question => a_plugin_crafts_by_the_worlds_recipe_answer_and_answers_its_own_craft_question ["plugins.automation.a-plugin-crafts-by-the-worlds-recipe-answer-and-answers-its-own-craft-question"],
    scenario_a_plugin_answers_the_question_after_its_own_give_or_use => a_plugin_answers_the_question_after_its_own_give_or_use ["plugins.automation.a-plugin-answers-the-question-after-its-own-give-or-use"],
    scenario_beneficial_spells_on_another_character_are_their_own_domain => beneficial_spells_on_another_character_are_their_own_domain ["plugins.automation.beneficial-spells-on-another-character-are-their-own-domain"],
    scenario_a_cast_with_no_target_takes_the_selections_domain => a_cast_with_no_target_takes_the_selections_domain ["plugins.automation.a-cast-with-no-target-takes-the-selections-domain"],
    scenario_a_compiled_plugin_counts_what_the_same_lua_plugin_counts => a_compiled_plugin_counts_what_the_same_lua_plugin_counts ["plugins.packages.a-compiled-plugin-counts-what-the-same-lua-plugin-counts"],
    scenario_the_players_own_movement_ends_a_plugins_movement_and_comes_first => the_players_own_movement_ends_a_plugins_movement_and_comes_first ["plugins.nav.the-players-own-movement-ends-a-plugins-movement-and-comes-first"],
    scenario_a_plugins_movement_gives_way_when_the_server_takes_control => a_plugins_movement_gives_way_when_the_server_takes_control ["plugins.nav.a-plugins-movement-gives-way-when-the-server-takes-control"],
    scenario_an_unloaded_or_suspended_plugin_lets_go_of_the_character => an_unloaded_or_suspended_plugin_lets_go_of_the_character ["plugins.nav.an-unloaded-or-suspended-plugin-lets-go-of-the-character"],
    scenario_an_attack_settles_on_what_the_server_does_with_it => an_attack_settles_on_what_the_server_does_with_it ["plugins.automation.an-attack-settles-on-what-the-server-does-with-it"],
    scenario_an_attacks_swing_goes_only_at_its_target => an_attacks_swing_goes_only_at_its_target ["plugins.automation.an-attacks-swing-goes-only-at-its-target"],
    scenario_a_package_loads_whatever_signature_file_it_carries => a_package_loads_whatever_signature_file_it_carries ["plugins.packages.a-package-loads-whatever-signature-file-it-carries"],
    scenario_a_plugin_reads_each_message_decoded_and_can_send_none => a_plugin_reads_each_message_decoded_and_can_send_none ["plugins.messages.a-plugin-reads-each-message-decoded-and-can-send-none"],
    scenario_a_plugin_hears_objects_change_and_move_and_finds_them_by_their_properties => a_plugin_hears_objects_change_and_move_and_finds_them_by_their_properties ["plugins.objects.a-plugin-hears-objects-change-and-move-and-finds-them-by-their-properties"],
    scenario_an_object_sent_again_while_held_is_still_loose_in_the_world => an_object_sent_again_while_held_is_still_loose_in_the_world ["plugins.objects.an-object-sent-again-while-held-is-still-loose-in-the-world"],
    scenario_a_plugin_reads_the_characters_fellowship_titles_augmentations_bars_and_options => a_plugin_reads_the_characters_fellowship_titles_augmentations_bars_and_options ["plugins.character.a-plugin-reads-the-characters-fellowship-titles-augmentations-bars-and-options"],
    scenario_utilitybelts_additions_to_the_expression_language_evaluate_as_documented => utilitybelts_additions_to_the_expression_language_evaluate_as_documented ["plugins.automation.utilitybelts-additions-to-the-expression-language-evaluate-as-documented"],
    scenario_a_plugin_draws_lines_rings_squares_text_and_nametags_in_the_world => a_plugin_draws_lines_rings_squares_text_and_nametags_in_the_world ["plugins.overlay.a-plugin-draws-lines-rings-squares-text-and-nametags-in-the-world"],
    scenario_a_canvas_and_a_chart_draw_what_a_plugin_gives_them => a_canvas_and_a_chart_draw_what_a_plugin_gives_them ["plugins.ui.a-canvas-and-a-chart-draw-what-a-plugin-gives-them"],
    scenario_text_inputs_sliders_rich_list_cells_tooltips_and_toasts_work_as_declared => text_inputs_sliders_rich_list_cells_tooltips_and_toasts_work_as_declared ["plugins.ui.text-inputs-sliders-rich-list-cells-tooltips-and-toasts-work-as-declared"],
    scenario_a_hotkey_runs_its_plugins_command_as_a_gesture => a_hotkey_runs_its_plugins_command_as_a_gesture ["plugins.ui.a-hotkey-runs-its-plugins-command-as-a-gesture"],
    scenario_a_plugin_calls_a_service_another_plugin_offers => a_plugin_calls_a_service_another_plugin_offers ["plugins.services.a-plugin-calls-a-service-another-plugin-offers"],
    scenario_a_file_the_player_picks_reaches_the_plugin_and_nothing_else_does => a_file_the_player_picks_reaches_the_plugin_and_nothing_else_does ["plugins.files.a-file-the-player-picks-reaches-the-plugin-and-nothing-else-does"],
    scenario_a_plugin_hides_and_moves_the_games_panels_and_lets_go_when_it_unloads => a_plugin_hides_and_moves_the_games_panels_and_lets_go_when_it_unloads ["plugins.ui.a-plugin-hides-and-moves-the-games-panels-and-lets-go-when-it-unloads"],
    scenario_a_mark_may_stay_on_top_of_what_stands_in_front_and_nametags_keep_to_the_nearest => a_mark_may_stay_on_top_of_what_stands_in_front_and_nametags_keep_to_the_nearest ["plugins.overlay.a-mark-may-stay-on-top-of-what-stands-in-front-and-nametags-keep-to-the-nearest"],
    scenario_a_press_on_the_map_is_heard_where_it_falls => a_press_on_the_map_is_heard_where_it_falls ["plugins.overlay.a-press-on-the-map-is-heard-where-it-falls"],
}

fn core(case: &str, id: &'static str) {
    assert_case("core", case);
    note_asserted(id);
}

/// A plugin audit message as the session hands it over: its type dword, then its payload.
fn ui_event<M: pyreal_protocol::Message>(m: &M) -> SessionEvent {
    let mut w = pyreal_protocol::archive::Writer::new();
    w.u32(M::OPCODE.0);
    m.write(&mut w).expect("the audit query writes");
    SessionEvent::UiEvent {
        opcode: M::OPCODE,
        blob: w.into_inner(),
    }
}

/// The run's clock counts whole frames: a tenth of a second is three frames every time.
#[test]
fn six_hundred_tenths_of_a_second_step_exactly_1800_frames() {
    let mut run = PluginRun::new();
    for _ in 0..600 {
        run.advance(0.1);
    }
    assert_eq!(run.frames(), 1_800);
    assert!((run.now() - 60.0).abs() < 1e-9, "{}", run.now());
    for _ in 0..360 {
        run.advance(10.0);
    }
    assert_eq!(run.frames(), 1_800 + 108_000);
}

fn the_audit_names_each_loaded_plugin_and_the_permissions_its_manifest_names() {
    let dir = pyreal_testkit::conformance::workspace_root()
        .join(CASES_DIR)
        .join("core/chat-filter");
    let mut run = PluginRun::new();
    run.load(read_package(&dir));
    let hook = PluginHook {
        host: run.into_host(),
    };
    let list = audit_reply(
        &ui_event(&AdminQueryPluginList { context: 7 }),
        Some(&hook as &dyn FrameHook),
    );
    let one = audit_reply(
        &ui_event(&AdminQueryPlugin {
            context: 8,
            plugin_name: "conformance.chatfilter".into(),
        }),
        Some(&hook as &dyn FrameHook),
    );
    let listed = matches!(&list, Some(AuditReply::List(r)) if r.context == 7 && r.plugin_list == "conformance.chatfilter 0.1.0");
    let described = matches!(&one, Some(AuditReply::One(r))
        if r.context == 8 && r.success == 1
            && r.name == "Conformance: chat-filter 0.1.0 (conformance.chatfilter)"
            && r.email == "permissions: chat.filter");
    assert!(listed && described, "list {list:?}, one {one:?}");
    note_asserted(
        "plugins.audit.the-audit-names-each-loaded-plugin-and-the-permissions-its-manifest-names",
    );
}

fn a_plugin_hears_each_line_and_prints_its_own_locally() {
    core(
        "chat-lines",
        "plugins.chat.a-plugin-hears-each-line-and-prints-its-own-locally",
    );
}

fn a_plugin_hides_incoming_lines() {
    core("chat-filter", "plugins.chat.a-plugin-hides-incoming-lines");
}

fn a_plugins_own_line_is_never_taken_for_a_command() {
    core(
        "chat-send",
        "plugins.chat.a-plugins-own-line-is-never-taken-for-a-command",
    );
}

/// A system line and a fellowship line holding web addresses, a Dereth Network channel's line,
/// the world's echo of the player's own line to the channel, and a tell from a character, heard
/// by a plugin naming no permission: each line as its kind and its text.
fn a_line_reaches_a_plugin_as_the_player_reads_it() {
    use pyreal_client_model::chat::text_type;
    use pyreal_primitives::ObjectId;
    use pyreal_protocol::comms::{
        CommunicationChannelBroadcastRecv, CommunicationHearDirectSpeech,
        CommunicationTextboxString,
    };
    let me = ObjectId(pyreal_testkit::plugins::SCRIPTED_PLAYER);
    let tell = |sender: u32, name: &str, message: &str| {
        ui_event(&CommunicationHearDirectSpeech {
            message: message.into(),
            sender_name: name.into(),
            sender_id: ObjectId(sender),
            target_id: me,
            text_type: text_type::SPEECH_DIRECT,
            secret_flags: 0,
        })
    };
    let mut run = PluginRun::new();
    run.load(Package {
        origin: "listener".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.listener\"\nname = \"Listener\"\nversion = \"1.0.0\"\napi = \"0.7\"\n"
                    .to_vec(),
            ),
            (
                "main.lua".to_owned(),
                b"on('chat.line', function(e) print(e.kind .. '|' .. e.text) end)\n".to_vec(),
            ),
        ]
        .into(),
    });
    run.scripted_world("Tester", Vec::new());
    run.advance(0.5);
    run.server_says(&[
        ui_event(&CommunicationTextboxString {
            text: "Notes at https://example.com/notes.".into(),
            text_type: 0,
        }),
        ui_event(&CommunicationChannelBroadcastRecv {
            channel: 0x800,
            sender_name: "Alba".into(),
            message: "see (https://example.com/a?b=1)".into(),
        }),
        // A network channel's line, from its stand-in id, and the world's echo of the player's.
        tell(
            0x6000_0007,
            "group@channel",
            "Person@world: meet at https://example.com/b",
        ),
        ui_event(&CommunicationTextboxString {
            text: "You tell group@channel, \"on my way\"".into(),
            text_type: text_type::SPEECH_DIRECT_SEND,
        }),
        tell(0x5000_0002, "Alba", "a private word"),
    ]);
    run.advance(0.2);
    assert_eq!(
        run.console("test.listener"),
        [
            "default|Notes at https://example.com/notes.",
            "fellowship|[Fellowship] <Tell:IIDString:0:Alba>Alba<\\Tell> says, \"see (https://example.com/a?b=1)\"",
            "channel|[group] <Tell:IIDString:0:Person@world>Person@world<\\Tell> says, \"meet at https://example.com/b\"",
            "channel_sent|[group] You say, \"on my way\"",
            "tell|<Tell:IIDString:1342177282:Alba>Alba<\\Tell> tells you, \"a private word\"",
        ],
        "the addresses as written, the channel's lines as channel lines, and the tell as a tell"
    );
    note_asserted("plugins.chat.a-line-reaches-a-plugin-as-the-player-reads-it");
}

fn a_claimed_command_reaches_its_plugin_and_the_clients_own_win() {
    core(
        "commands",
        "plugins.commands.a-claimed-command-reaches-its-plugin-and-the-clients-own-win",
    );
}

fn state_changes_arrive_in_the_order_the_client_applied_them() {
    core(
        "events-order",
        "plugins.events.state-changes-arrive-in-the-order-the-client-applied-them",
    );
}

fn a_failing_or_runaway_plugin_is_suspended() {
    assert_case("core", "faults");
    core(
        "budget",
        "plugins.faults.a-failing-or-runaway-plugin-is-suspended-and-the-client-carries-on",
    );
}

fn a_plugin_that_needs_what_the_host_lacks_is_refused() {
    assert_case("core", "optional-unknown");
    core(
        "refused",
        "plugins.load.a-plugin-that-needs-what-the-host-lacks-is-refused-with-the-reason",
    );
}

fn a_plugin_reaches_nothing_but_its_package_and_the_host() {
    core(
        "sandbox",
        "plugins.sandbox.a-plugin-reaches-nothing-but-its-package-and-the-host",
    );
}

fn the_character_store_opens_at_login_and_keeps_plain_values() {
    core(
        "store",
        "plugins.store.the-character-store-opens-at-login-and-keeps-plain-values",
    );
}

fn timers_and_sleeping_tasks_run_on_the_frame_clock() {
    assert_case("core", "budget-left");
    core(
        "timers",
        "plugins.tasks.timers-and-sleeping-tasks-run-on-the-frame-clock",
    );
}

fn a_declared_window_takes_clicks_and_changes() {
    core(
        "ui-window",
        "plugins.ui.a-declared-window-takes-clicks-and-changes",
    );
}

fn a_click_loots_a_corpse_one_awaited_request_at_a_time() {
    core(
        "loot-by-hand",
        "plugins.actions.a-click-loots-a-corpse-one-awaited-request-at-a-time",
    );
}

fn a_trade_and_a_salvage_end_at_the_servers_word() {
    core(
        "trade-and-salvage",
        "plugins.actions.a-trade-and-a-salvage-end-at-the-servers-word",
    );
}

/// A teleport notice can arrive before the answer to the use that opened a portal.
/// The notice also arrives when a character simply walks through a portal.
fn a_teleport_notice_leaves_a_use_to_its_own_answer() {
    use pyreal_protocol::comms::CommunicationWeenieError;
    use pyreal_rules::weenie::item_type;
    use pyreal_testkit::plugins::{ui_event, ScriptedObject};
    const PORTAL: u32 = 0x8000_0D05;
    let mut run = PluginRun::new();
    let main = format!(
        r#"
commands.add("go", "", function()
    task.spawn(function() print("go", pawait(act.use({PORTAL}))) end)
end)
"#
    );
    run.load(Package {
        origin: "portal".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.portal\"\nname = \"Portal\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\n[permissions]\n\"act.interactive\" = \"Use the portal.\"\n"
                    .to_vec(),
            ),
            ("main.lua".to_owned(), main.into_bytes()),
        ]
        .into(),
    });
    run.scripted_world(
        "Tester",
        vec![ScriptedObject {
            id: PORTAL,
            name: "Gateway".to_owned(),
            obj_type: item_type::PORTAL,
            place: Some((42.2, 33.80001)),
            ..ScriptedObject::default()
        }],
    );
    run.advance(0.5);
    let notice = |error_type| ui_event(&CommunicationWeenieError { error_type });
    for too_soon in [false, true] {
        run.type_line("/go");
        run.advance(1.0 / 30.0);
        if too_soon {
            run.server_says(&[notice(0x003C), notice(0x04A7)]);
        } else {
            run.server_says(&[notice(0x003C)]);
        }
        run.advance(2.0);
    }
    assert_eq!(
        run.console("test.portal"),
        ["go\ttrue\tnil", "go\tfalse\trefused (0x04A7)"]
    );
    note_asserted("plugins.actions.a-teleport-notice-leaves-a-use-to-its-own-answer");
}

/// An action's promise settles on the answer to that action. After a vendor's window closes, the
/// server refuses a tell the character sent (the one told is not there: a vendor answered by
/// tell) while a use, a buy and a give are each waiting for their own answer: the refusal is the
/// tell's, and each still ends as the server answers it. So it does when the notice is that the
/// lifestone's magic protects the character from a monster's attack.
fn a_refusal_of_something_the_character_said_settles_no_action() {
    use pyreal_protocol::comms::CommunicationWeenieError;
    use pyreal_rules::weenie::item_type;
    use pyreal_testkit::plugins::{ScriptedObject, ScriptedVendor, SCRIPTED_PLAYER};
    const VENDOR: u32 = 0x8000_0D00;
    const TAPER: u32 = 0x8000_0D01;
    const BREAD: u32 = 0x8000_0D02;
    const GIFT: u32 = 0x8000_0D03;
    const FRIEND: u32 = 0x8000_0D04;
    /// `CharacterNotAvailable`: the one a tell was sent to is not there.
    const NOT_THERE: u32 = 0x052B;
    /// `TheLifestoneMagicProtectsYou`, sent as a monster attacks.
    const PROTECTED: u32 = 0x0502;
    /// `ActionCancelled`, the end of an attack, and `YoureTooBusy`.
    const CANCELLED: u32 = 0x0036;
    const TOO_BUSY: u32 = 0x001D;
    let main = format!(
        r#"
local function act_on(name, p)
	task.spawn(function()
		print(name, pawait(p))
	end)
end
commands.add("open", "", function() act_on("open", act.use({VENDOR})) end)
commands.add("close", "", function() act_on("close", vendor.close()) end)
commands.add("buy", "", function() act_on("buy", vendor.buy({{ {{ id = {TAPER}, count = 5 }} }})) end)
commands.add("eat", "", function() act_on("eat", act.use({BREAD})) end)
commands.add("give", "", function() act_on("give", items.give({GIFT}, {FRIEND})) end)
"#
    );
    let package = Package {
        origin: "answers".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.answers\"\nname = \"Answers\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\n[permissions]\n\"act.interactive\" = \"Acts when typed to.\"\n"
                    .to_vec(),
            ),
            ("main.lua".to_owned(), main.into_bytes()),
        ]
        .into(),
    };
    let mut run = PluginRun::new();
    run.load(package);
    run.scripted_world(
        "Tester",
        vec![
            ScriptedObject {
                id: VENDOR,
                name: "Tester the Shopkeeper".into(),
                obj_type: item_type::CREATURE,
                place: Some((42.2, 33.80001)),
                vendor: Some(ScriptedVendor {
                    buys: 0,
                    ..ScriptedVendor::default()
                }),
                ..ScriptedObject::default()
            },
            ScriptedObject {
                id: TAPER,
                name: "Prismatic Taper".into(),
                obj_type: item_type::SPELL_COMPONENTS,
                container: Some(VENDOR),
                value: 5,
                max_stack: Some(1000),
                ..ScriptedObject::default()
            },
            ScriptedObject {
                id: BREAD,
                name: "Bread".into(),
                obj_type: item_type::FOOD,
                container: Some(SCRIPTED_PLAYER),
                ..ScriptedObject::default()
            },
            ScriptedObject {
                id: GIFT,
                name: "Token".into(),
                obj_type: item_type::MISC,
                container: Some(SCRIPTED_PLAYER),
                ..ScriptedObject::default()
            },
            ScriptedObject {
                id: FRIEND,
                name: "Training Master".into(),
                obj_type: item_type::CREATURE,
                place: Some((42.2, 33.80002)),
                ..ScriptedObject::default()
            },
        ],
    );
    run.set_coins(1000);
    run.advance(0.5);
    let notice =
        |error_type| pyreal_testkit::plugins::ui_event(&CommunicationWeenieError { error_type });
    run.type_line("/open");
    run.advance(1.0);
    run.type_line("/close");
    run.advance(1.0);
    let attack_over =
        pyreal_testkit::plugins::ui_event(&pyreal_protocol::combat::CombatHandleAttackDoneEvent {
            error: CANCELLED,
        });
    // The vendor used again, a buy, a use and a give: each sent, and a frame later the tell's
    // refusal and the protection's notice, before its own answer. Then the end of an attack the
    // action cut short, and of one the server refused.
    for line in ["/open", "/buy", "/eat", "/give"] {
        run.type_line(line);
        run.advance(1.0 / 30.0);
        run.server_says(&[notice(NOT_THERE), notice(PROTECTED)]);
        run.advance(1.0 / 30.0);
        run.server_says(&[attack_over.clone(), notice(CANCELLED)]);
        run.advance(1.0 / 30.0);
        run.server_says(&[notice(TOO_BUSY), attack_over.clone()]);
        run.advance(2.0);
    }
    assert_eq!(
        run.console("test.answers"),
        ["open", "close", "open", "buy", "eat", "give"]
            .map(|name| format!("{name}\ttrue\tnil"))
            .to_vec()
    );
    note_asserted("plugins.actions.a-refusal-of-something-the-character-said-settles-no-action");
}

/// A plugin's `quests.refresh_flags` asks a server that lists quests with `@questlog` for that
/// alone, and any other for `@myquests` and the line that bounds its answer.
#[test]
fn the_quest_flags_are_asked_for_with_the_server_s_own_command() {
    let manifest = "id = \"test.flags\"\nname = \"Flags\"\nversion = \"0.1.0\"\napi = \"0.10\"\n\
                    [capabilities]\nrequired = [\"quests.flags\"]\n";
    let main = "commands.add(\"flags\", \"ask\", function() quests.refresh_flags() end)\n";
    for (quest_log, asked) in [
        (false, vec!["@myquests", "@quests-end"]),
        (true, vec!["@questlog"]),
    ] {
        let mut run = PluginRun::new();
        run.load(Package {
            origin: "flags".into(),
            files: [("plugin.toml", manifest), ("main.lua", main)]
                .map(|(name, text)| (name.to_owned(), text.as_bytes().to_vec()))
                .into(),
        });
        run.scripted_world("Tester", Vec::new());
        run.world_mut().journal.set_quest_log(quest_log);
        run.advance(0.5);
        run.type_line("/flags");
        run.advance(0.5);
        let sent: Vec<String> = run
            .sent()
            .into_iter()
            .filter(|l| l.contains("quest"))
            .collect();
        assert_eq!(sent.len(), asked.len(), "{sent:?}");
        for (line, command) in sent.iter().zip(asked) {
            assert!(line.contains(command), "{line}");
        }
    }
}

/// A friend add of a name no character has fails with the server's own words: as the game's own
/// server said them, in a transient line, or as a server that says them in chat does, in a line of
/// the default type. So does an add of the character itself, in the chat line the servers answer
/// it with. The same words with no add out settle nothing, and another transient line while an add
/// is out does not settle it.
fn a_friend_add_of_a_name_no_character_has_fails_with_the_servers_words() {
    use pyreal_protocol::comms::{CommunicationTextboxString, CommunicationTransientString};
    use pyreal_testkit::plugins::ui_event;
    const MAIN: &str = r#"
commands.add("add", "", function()
	task.spawn(function()
		print("add", pawait(social.friend_add("Nobody")))
	end)
end)
"#;
    let package = Package {
        origin: "friends".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.friends\"\nname = \"Friends\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\n[permissions]\n\"act.interactive\" = \"Acts when typed to.\"\n"
                    .to_vec(),
            ),
            ("main.lua".to_owned(), MAIN.as_bytes().to_vec()),
        ]
        .into(),
    };
    let mut run = PluginRun::new();
    run.load(package);
    run.scripted_world("Tester", Vec::new());
    run.advance(0.5);
    let transient = |text: &str| {
        ui_event(&CommunicationTransientString {
            text: text.to_owned(),
        })
    };
    let said = |text: &str| {
        ui_event(&CommunicationTextboxString {
            text: text.to_owned(),
            text_type: 0,
        })
    };
    // Each add sent, and a frame later the server's answer.
    let add = |run: &mut PluginRun, answer: SessionEvent| {
        run.type_line("/add");
        run.advance(1.0 / 30.0);
        run.server_says(&[answer]);
    };
    add(&mut run, transient("That character does not exist."));
    run.advance(1.0);
    add(&mut run, said("That character does not exist"));
    run.advance(1.0);
    add(
        &mut run,
        said("Sorry, but you can't be friends with yourself."),
    );
    run.advance(1.0);
    run.server_says(&[
        transient("That character does not exist."),
        said("That character does not exist"),
    ]);
    run.advance(1.0);
    assert_eq!(run.console("test.friends").len(), 3, "nothing more settled");
    add(&mut run, transient("You can't do that now."));
    run.advance(11.0);
    assert_eq!(
        run.console("test.friends"),
        [
            "add\tfalse\trefused (That character does not exist.)",
            "add\tfalse\trefused (That character does not exist)",
            "add\tfalse\trefused (Sorry, but you can't be friends with yourself.)",
            "add\tfalse\ttimeout",
        ]
        .map(str::to_owned)
        .to_vec()
    );
    note_asserted(
        "plugins.actions.a-friend-add-of-a-name-no-character-has-fails-with-the-servers-words",
    );
}

/// The server puts the character in a fellowship named Hunters, led by `leader` (id and name),
/// with the character and `fellows` (id and name) as its members.
fn fellowship(run: &mut PluginRun, leader: (u32, &str), fellows: &[(u32, &str)]) {
    use pyreal_protocol::social::{Fellow, Fellowship, FellowshipFullUpdate, FellowshipLocks};
    let me = pyreal_testkit::plugins::SCRIPTED_PLAYER;
    let fellow = |id: u32, name: &str| {
        (
            id,
            Fellow {
                name: name.into(),
                level: 10,
                ..Fellow::default()
            },
        )
    };
    let mut entries = vec![fellow(me, "Tester")];
    if leader.0 != me {
        entries.push(fellow(leader.0, leader.1));
    }
    for &(id, name) in fellows {
        entries.push(fellow(id, name));
    }
    run.server_says(&[pyreal_testkit::plugins::ui_event(&FellowshipFullUpdate(
        Fellowship {
            members: pyreal_protocol::archive::PackedHash {
                table_size: 16,
                entries,
            },
            name: "Hunters".into(),
            leader: pyreal_primitives::ObjectId(leader.0),
            share_xp: 1,
            even_xp_split: 0,
            open_fellow: 1,
            locked: 0,
            fellows_departed: pyreal_protocol::archive::PackedHash::default(),
            locks: FellowshipLocks::default(),
        },
    ))]);
}

/// A fellowship recruit the client's own checks would not send fails at once, with nothing sent,
/// naming the check that stopped it: the character in no fellowship, or a target the client does
/// not know as a player, whether out of sight or one the world holds that is not a player.
fn a_fellowship_recruit_the_client_would_not_send_fails_naming_the_check_that_stopped_it() {
    use pyreal_rules::weenie::{bitfield, item_type};
    use pyreal_testkit::plugins::{ScriptedObject, SCRIPTED_PLAYER};
    const BOB: u32 = 0x5000_0002;
    const MONSTER: u32 = 0x8000_0C01;
    const OUT_OF_SIGHT: u32 = 0x5000_0BAD;
    let main = r#"
local function act_on(name, p)
	task.spawn(function()
		print(name, pawait(p))
	end)
end
commands.add("recruit", "", function(args) act_on("recruit", social.fellowship_recruit(tonumber(args))) end)
"#;
    let package = Package {
        origin: "fellows".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.fellows\"\nname = \"Fellows\"\nversion = \"1.0.0\"\napi = \"0.7\"\n"
                    .to_vec(),
            ),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    };
    let mut run = PluginRun::new();
    run.load(package);
    run.scripted_world(
        "Tester",
        vec![
            ScriptedObject {
                id: BOB,
                name: "Bob".into(),
                obj_type: item_type::CREATURE,
                bitfield: bitfield::PLAYER,
                place: Some((42.2, 33.80002)),
                ..ScriptedObject::default()
            },
            ScriptedObject {
                id: MONSTER,
                name: "Drudge Skulker".into(),
                obj_type: item_type::CREATURE,
                place: Some((42.2, 33.80003)),
                ..ScriptedObject::default()
            },
        ],
    );
    run.advance(0.5);
    // In no fellowship: a recruit fails saying the character is in none.
    run.type_line(&format!("/recruit {BOB}"));
    run.advance(0.5);
    // In a fellowship: a target the client doesn't know as a player fails saying it is not one,
    // out of sight or one the world holds that is not a player.
    fellowship(&mut run, (SCRIPTED_PLAYER, "Tester"), &[]);
    run.type_line(&format!("/recruit {OUT_OF_SIGHT}"));
    run.advance(0.5);
    run.type_line(&format!("/recruit {MONSTER}"));
    run.advance(0.5);
    assert_eq!(
        run.console("test.fellows"),
        [
            "recruit\tfalse\trefused by the client (not in a fellowship)",
            "recruit\tfalse\trefused by the client (not a player)",
            "recruit\tfalse\trefused by the client (not a player)",
        ]
        .map(str::to_owned)
        .to_vec()
    );
    note_asserted(
        "plugins.actions.a-fellowship-recruit-the-client-would-not-send-fails-naming-the-check-that-stopped-it",
    );
}

/// A fellowship leadership the client's own checks would not send fails at once, with nothing
/// sent, naming the check that stopped it: the character in no fellowship, the leadership of the
/// character itself in a fellowship led by another, or of one not in the character's fellowship.
fn a_fellowship_leadership_the_client_would_not_send_fails_naming_the_check_that_stopped_it() {
    use pyreal_rules::weenie::{bitfield, item_type};
    use pyreal_testkit::plugins::{ScriptedObject, SCRIPTED_PLAYER};
    const BOB: u32 = 0x5000_0002;
    const CAROL: u32 = 0x5000_0003;
    let main = r#"
local function act_on(name, p)
	task.spawn(function()
		print(name, pawait(p))
	end)
end
commands.add("leader", "", function(args) act_on("leader", social.fellowship_leader(tonumber(args))) end)
"#;
    let package = Package {
        origin: "fellows".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.fellows\"\nname = \"Fellows\"\nversion = \"1.0.0\"\napi = \"0.7\"\n"
                    .to_vec(),
            ),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    };
    let mut run = PluginRun::new();
    run.load(package);
    run.scripted_world(
        "Tester",
        vec![
            ScriptedObject {
                id: BOB,
                name: "Bob".into(),
                obj_type: item_type::CREATURE,
                bitfield: bitfield::PLAYER,
                place: Some((42.2, 33.80002)),
                ..ScriptedObject::default()
            },
            ScriptedObject {
                id: CAROL,
                name: "Carol".into(),
                obj_type: item_type::CREATURE,
                bitfield: bitfield::PLAYER,
                place: Some((42.2, 33.80003)),
                ..ScriptedObject::default()
            },
        ],
    );
    run.advance(0.5);
    // In no fellowship: a leadership fails saying the character is in none.
    run.type_line(&format!("/leader {BOB}"));
    run.advance(0.5);
    // In a fellowship led by Bob: the character itself fails saying so, and one not in the
    // fellowship fails saying it is not a member.
    fellowship(&mut run, (BOB, "Bob"), &[]);
    run.type_line(&format!("/leader {SCRIPTED_PLAYER}"));
    run.advance(0.5);
    run.type_line(&format!("/leader {CAROL}"));
    run.advance(0.5);
    assert_eq!(
        run.console("test.fellows"),
        [
            "leader\tfalse\trefused by the client (not in a fellowship)",
            "leader\tfalse\trefused by the client (the character itself)",
            "leader\tfalse\trefused by the client (not a member)",
        ]
        .map(str::to_owned)
        .to_vec()
    );
    note_asserted(
        "plugins.actions.a-fellowship-leadership-the-client-would-not-send-fails-naming-the-check-that-stopped-it",
    );
}

/// A refusal of the action itself still fails it, with the reason the server gave: a buy refused
/// naming the item bought, or refused whole (the server's failed save of the character, its reason
/// with the acknowledgement); a sale refused naming the item sold; a use on a target refused
/// naming the target; a trade add refused naming the item; a cast refused outright.
fn a_refusal_of_the_action_itself_fails_it_with_its_reason() {
    use pyreal_protocol::comms::CommunicationWeenieError;
    use pyreal_protocol::objects::{CharacterServerSaysAttemptFailed, ItemUseDone};
    use pyreal_protocol::trade::{TradeRegisterTrade, TradeTradeFailure};
    use pyreal_rules::weenie::item_type;
    use pyreal_testkit::plugins::{ui_event, ScriptedObject, ScriptedVendor, SCRIPTED_PLAYER};
    const VENDOR: u32 = 0x8000_0D10;
    const TAPER: u32 = 0x8000_0D11;
    const DAGGER: u32 = 0x8000_0D12;
    const KIT: u32 = 0x8000_0D13;
    const GIFT: u32 = 0x8000_0D14;
    const FRIEND: u32 = 0x8000_0D15;
    const WAND: u32 = 0x8000_0D16;
    let main = format!(
        r#"
local fight = require("dereth.combat")
local function act_on(name, p)
	task.spawn(function()
		print(name, pawait(p))
	end)
end
commands.add("open", "", function() act_on("open", act.use({VENDOR})) end)
commands.add("buy", "", function() act_on("buy", vendor.buy({{ {{ id = {TAPER}, count = 5 }} }})) end)
commands.add("sell", "", function() act_on("sell", vendor.sell({{ {DAGGER} }})) end)
commands.add("close", "", function() act_on("close", vendor.close()) end)
commands.add("useon", "", function() act_on("useon", act.use_on({KIT}, {FRIEND})) end)
commands.add("trade", "", function() act_on("trade", trade.add({GIFT})) end)
commands.add("magic", "", function() task.spawn(function() print("magic", fight.ready_magic()) end) end)
commands.add("cast", "", function() act_on("cast", magic.cast(1)) end)
"#
    );
    let package = Package {
        origin: "own".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.own\"\nname = \"Own\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\n[permissions]\n\"act.interactive\" = \"Acts when typed to.\"\n"
                    .to_vec(),
            ),
            ("main.lua".to_owned(), main.into_bytes()),
        ]
        .into(),
    };
    let held = |id: u32, name: &str, obj_type: u32| ScriptedObject {
        id,
        name: name.into(),
        obj_type,
        container: Some(SCRIPTED_PLAYER),
        value: 50,
        ..ScriptedObject::default()
    };
    let mut run = PluginRun::new();
    run.load(package);
    run.scripted_world(
        "Tester",
        vec![
            ScriptedObject {
                id: VENDOR,
                name: "Tester the Shopkeeper".into(),
                obj_type: item_type::CREATURE,
                place: Some((42.2, 33.80001)),
                vendor: Some(ScriptedVendor {
                    buys: item_type::MELEE_WEAPON,
                    ..ScriptedVendor::default()
                }),
                ..ScriptedObject::default()
            },
            ScriptedObject {
                id: TAPER,
                name: "Prismatic Taper".into(),
                obj_type: item_type::SPELL_COMPONENTS,
                container: Some(VENDOR),
                value: 5,
                max_stack: Some(1000),
                ..ScriptedObject::default()
            },
            held(DAGGER, "Rusty Dagger", item_type::MELEE_WEAPON),
            held(KIT, "Healing Kit", item_type::MISC),
            held(GIFT, "Token", item_type::MISC),
            ScriptedObject {
                locations: Some(0x0100_0000),
                ..held(WAND, "Wand", item_type::CASTER)
            },
            ScriptedObject {
                id: FRIEND,
                name: "Friend".into(),
                obj_type: item_type::CREATURE,
                place: Some((42.2, 33.80002)),
                ..ScriptedObject::default()
            },
        ],
    );
    run.set_coins(1000);
    run.advance(0.5);
    let attempt = |object: u32, reason: u32| {
        ui_event(&CharacterServerSaysAttemptFailed {
            object: pyreal_primitives::ObjectId(object),
            reason,
        })
    };
    // Each action sent, and a frame later its refusal, before anything else answers it.
    let act = |run: &mut PluginRun, line: &str, refusal: Vec<_>| {
        run.type_line(line);
        run.advance(1.0 / 30.0);
        if !refusal.is_empty() {
            run.server_says(&refusal);
        }
        run.advance(2.0);
    };
    act(&mut run, "/open", Vec::new());
    act(&mut run, "/buy", vec![attempt(TAPER, 0x002A)]);
    act(
        &mut run,
        "/buy",
        vec![
            attempt(SCRIPTED_PLAYER, 0),
            ui_event(&ItemUseDone {
                failure_type: 0x001D,
            }),
        ],
    );
    act(&mut run, "/sell", vec![attempt(DAGGER, 0x002B)]);
    act(&mut run, "/useon", vec![attempt(FRIEND, 0x002C)]);
    run.server_says(&[ui_event(&TradeRegisterTrade {
        initiator: pyreal_primitives::ObjectId(SCRIPTED_PLAYER),
        partner: pyreal_primitives::ObjectId(FRIEND),
        stamp: 1.0,
    })]);
    act(
        &mut run,
        "/trade",
        vec![ui_event(&TradeTradeFailure {
            item: pyreal_primitives::ObjectId(GIFT),
            reason: 0x002D,
        })],
    );
    act(&mut run, "/magic", Vec::new());
    act(
        &mut run,
        "/cast",
        vec![ui_event(&CommunicationWeenieError { error_type: 0x0401 })],
    );
    assert_eq!(
        run.console("test.own"),
        [
            "open\ttrue\tnil",
            "buy\tfalse\trefused (0x002A)",
            "buy\tfalse\trefused (0x001D)",
            "sell\tfalse\trefused (0x002B)",
            "useon\tfalse\trefused (0x002C)",
            "trade\tfalse\trefused (0x002D)",
            "magic\ttrue\tnil",
            "cast\tfalse\trefused (0x0401)",
        ]
        .map(str::to_owned)
        .to_vec()
    );
    note_asserted("plugins.actions.a-refusal-of-the-action-itself-fails-it-with-its-reason");
}

/// A plugin that casts when typed to: `/cast` a spell of the character's, `/wand` the wielded
/// wand's own at a friend. The character is in the magic stance.
fn a_run_that_casts() -> PluginRun {
    use pyreal_rules::weenie::item_type;
    use pyreal_testkit::plugins::{ScriptedObject, SCRIPTED_PLAYER};
    const WAND: u32 = 0x8000_0D20;
    const FRIEND: u32 = 0x8000_0D21;
    let main = format!(
        r#"
local fight = require("dereth.combat")
local function act_on(name, p)
	task.spawn(function()
		print(name, pawait(p))
	end)
end
commands.add("magic", "", function() task.spawn(function() print("magic", fight.ready_magic()) end) end)
commands.add("cast", "", function() act_on("cast", magic.cast(1)) end)
commands.add("wand", "", function() act_on("wand", act.use_on({WAND}, {FRIEND})) end)
"#
    );
    let mut run = PluginRun::new();
    run.load(Package {
        origin: "casts".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.casts\"\nname = \"Casts\"\nversion = \"1.0.0\"\napi = \"0.7\"\n\n[permissions]\n\"act.interactive\" = \"Casts when typed to.\"\n"
                    .to_vec(),
            ),
            ("main.lua".to_owned(), main.into_bytes()),
        ]
        .into(),
    });
    run.scripted_world(
        "Tester",
        vec![
            ScriptedObject {
                id: WAND,
                name: "Wand".into(),
                obj_type: item_type::CASTER,
                container: Some(SCRIPTED_PLAYER),
                locations: Some(0x0100_0000),
                ..ScriptedObject::default()
            },
            ScriptedObject {
                id: FRIEND,
                name: "Friend".into(),
                obj_type: item_type::CREATURE,
                place: Some((42.2, 33.80002)),
                ..ScriptedObject::default()
            },
        ],
    );
    run.advance(0.5);
    run.type_line("/magic");
    run.advance(2.0);
    run
}

/// The character heard saying a spell's words.
fn spell_words() -> pyreal_client_net::client_session::SessionEvent {
    pyreal_testkit::plugins::ui_event(&pyreal_protocol::comms::CommunicationHearSpeech {
        message: "Malar Cazael".into(),
        sender_name: "Tester".into(),
        sender_id: pyreal_primitives::ObjectId(pyreal_testkit::plugins::SCRIPTED_PLAYER),
        text_type: pyreal_client_model::chat::text_type::SPELLCASTING,
    })
}

/// A server that refuses a cast says so before it acknowledges it, and the acknowledgement itself
/// has no error: in words (a transient line) or as an error. A line that comes once the character
/// has said the spell's words, or that a link was made, is no refusal.
fn a_cast_the_server_refuses_in_words_fails_with_them() {
    use pyreal_protocol::comms::{CommunicationTransientString, CommunicationWeenieError};
    use pyreal_protocol::objects::ItemUseDone;
    use pyreal_testkit::plugins::ui_event;
    let mut run = a_run_that_casts();
    let line = |text: &str| ui_event(&CommunicationTransientString { text: text.into() });
    let error = |error_type: u32| ui_event(&CommunicationWeenieError { error_type });
    let done = || ui_event(&ItemUseDone { failure_type: 0 });
    // Each asked for, and what the server says a frame later, before its own answer comes.
    for (ask, said) in [
        ("/cast", vec![vec![line("No spell for them."), done()]]),
        ("/cast", vec![vec![line("Not on them.")], vec![done()]]),
        ("/cast", vec![vec![error(0x03FF), done()]]),
        (
            "/cast",
            vec![
                vec![spell_words()],
                vec![line("You're exhausted!")],
                vec![done()],
            ],
        ),
        (
            "/cast",
            vec![
                vec![line("Someone is busy.")],
                vec![spell_words()],
                vec![done()],
            ],
        ),
        ("/cast", vec![vec![error(0x04A1)], vec![done()]]),
        ("/cast", vec![vec![done()]]),
        ("/wand", vec![vec![line("Not with a wand."), done()]]),
        ("/wand", vec![vec![done()]]),
    ] {
        run.type_line(ask);
        run.advance(1.0 / 30.0);
        for events in said {
            run.server_says(&events);
        }
        run.advance(2.0);
    }
    assert_eq!(
        run.console("test.casts"),
        [
            "magic\ttrue\tnil",
            "cast\tfalse\trefused (No spell for them.)",
            "cast\tfalse\trefused (Not on them.)",
            "cast\tfalse\trefused (0x03FF)",
            "cast\ttrue\tnil",
            "cast\ttrue\tnil",
            "cast\ttrue\tnil",
            "cast\ttrue\tnil",
            "wand\tfalse\trefused (Not with a wand.)",
            "wand\ttrue\tnil",
        ]
        .map(str::to_owned)
        .to_vec()
    );
    note_asserted("plugins.actions.a-cast-the-server-refuses-in-words-fails-with-them");
}

/// A cast the server refuses once the character has said its words ends twice: with the refusal,
/// and with no error a second later. A plugin's next cast is not sent before that second end, which
/// would answer it, nor kept waiting for good when none comes.
fn a_cast_behind_one_refused_after_its_words_waits_for_the_servers_second_end() {
    use pyreal_protocol::objects::ItemUseDone;
    use pyreal_testkit::plugins::ui_event;
    const OUT_OF_REACH: u32 = 0x0550;
    let casts = |run: &PluginRun| run.sent().iter().filter(|s| s.starts_with("cast ")).count();
    let mut run = a_run_that_casts();
    let refused = |run: &mut PluginRun, words: bool| {
        run.fail_casts([OUT_OF_REACH]);
        run.type_line("/cast");
        run.advance(1.0 / 30.0);
        if words {
            run.server_says(&[spell_words()]);
        }
        run.advance(0.2);
    };
    // The second end comes: the next cast goes then, and is answered by its own end.
    refused(&mut run, true);
    let before = casts(&run);
    run.fail_casts([0x0402]);
    run.type_line("/cast");
    run.advance(0.8);
    assert_eq!(casts(&run), before, "sent before the server was done");
    run.server_says(&[ui_event(&ItemUseDone { failure_type: 0 })]);
    run.advance(0.5);
    assert_eq!(casts(&run), before + 1);
    // None comes: the next cast goes all the same.
    refused(&mut run, true);
    let before = casts(&run);
    run.type_line("/cast");
    run.advance(1.0);
    assert_eq!(casts(&run), before);
    run.advance(2.0);
    assert_eq!(casts(&run), before + 1, "held up for good");
    // Refused before the words: nothing more is owed.
    refused(&mut run, false);
    let before = casts(&run);
    run.type_line("/cast");
    run.advance(0.5);
    assert_eq!(casts(&run), before + 1);
    assert_eq!(
        run.console("test.casts"),
        [
            "magic\ttrue\tnil",
            "cast\tfalse\tfailed (0x0550)",
            "cast\tfalse\tfailed (0x0402)",
            "cast\tfalse\tfailed (0x0550)",
            "cast\ttrue\tnil",
            "cast\tfalse\tfailed (0x0550)",
            "cast\ttrue\tnil",
        ]
        .map(str::to_owned)
        .to_vec()
    );
    note_asserted("plugins.actions.a-cast-behind-one-refused-after-its-words-waits-for-the-servers-second-end");
}

fn an_item_used_on_a_target_sends_one_use_with_target_and_a_wielded_caster_stays_in_hand() {
    core(
        "use-on",
        "plugins.actions.an-item-used-on-a-target-sends-one-use-with-target-and-a-wielded-caster-stays-in-hand",
    );
}

fn an_appraisal_settles_its_promise_with_what_it_told() {
    core(
        "appraise",
        "plugins.actions.an-appraisal-settles-its-promise-with-what-it-told",
    );
}

fn without_a_gesture_an_action_needs_its_domain_and_the_worlds_leave() {
    core(
        "gestures",
        "plugins.actions.without-a-gesture-an-action-needs-its-domain-and-the-worlds-leave",
    );
}

fn the_global_world_and_character_stores_keep_values_within_their_quota() {
    core(
        "store-scopes",
        "plugins.store.the-global-world-and-character-stores-keep-values-within-their-quota",
    );
}

fn tabs_a_number_and_a_choice_take_the_players_changes() {
    assert_case("ui", "controls");
    note_asserted("plugins.ui.tabs-a-number-and-a-choice-take-the-players-changes");
}

fn the_plugin_bar_shows_each_plugin_and_toggles_its_main_window() {
    assert_case("ui", "bar");
    note_asserted("plugins.ui.the-plugin-bar-shows-each-plugin-and-toggles-its-main-window");
}

fn a_resizable_window_takes_the_players_size_within_its_bounds() {
    assert_case("ui", "resize");
    note_asserted("plugins.ui.a-resizable-window-takes-the-players-size-within-its-bounds");
}

fn a_window_with_a_minimize_button_rolls_up_and_back() {
    assert_case("ui", "minimize");
    note_asserted("plugins.ui.a-window-with-a-minimize-button-rolls-up-and-back");
}

fn a_node_stretches_across_its_container_unless_it_keeps_its_own_size() {
    assert_case("ui", "layout-stretch");
    note_asserted("plugins.ui.a-node-stretches-across-its-container-unless-it-keeps-its-own-size");
}

fn growing_nodes_share_the_room_left_in_proportion_within_their_bounds() {
    assert_case("ui", "layout-grow");
    assert_case("ui", "layout-bounds");
    note_asserted("plugins.ui.growing-nodes-share-the-room-left-in-proportion-within-their-bounds");
}

fn where_nothing_says_the_last_list_or_text_box_grows() {
    assert_case("ui", "layout-auto");
    note_asserted("plugins.ui.where-nothing-says-the-last-list-or-text-box-grows");
}

fn a_lists_columns_are_fixed_or_share_its_width() {
    assert_case("ui", "layout-columns");
    note_asserted("plugins.ui.a-lists-columns-are-fixed-or-share-its-width");
}

fn a_window_shorter_than_its_nodes_scrolls_through_them() {
    assert_case("ui", "layout-scroll");
    note_asserted("plugins.ui.a-window-shorter-than-its-nodes-scrolls-through-them");
}

fn with_tabs_only_the_pages_content_scrolls() {
    assert_case("ui", "layout-tabs-scroll");
    note_asserted("plugins.ui.with-tabs-only-the-pages-content-scrolls");
}

fn while_the_huds_are_unlocked_a_huds_controls_take_no_input() {
    assert_case("ui", "hud-unlock");
    note_asserted("plugins.ui.while-the-huds-are-unlocked-a-huds-controls-take-no-input");
}

fn the_spell_book_is_read_whole_or_a_page_at_a_time() {
    core(
        "spell-book",
        "plugins.game.the-spell-book-is-read-whole-or-a-page-at-a-time",
    );
}

fn a_spell_is_found_by_its_name_known_ones_first() {
    core(
        "spell-find",
        "plugins.game.a-spell-is-found-by-its-name-known-ones-first",
    );
}

fn a_hud_is_kept_with_its_anchor_and_changes_like_a_window() {
    assert_case("ui", "hud");
    note_asserted("plugins.ui.a-hud-is-kept-with-its-anchor-and-changes-like-a-window");
}

fn markers_are_kept_with_what_they_mark_and_go_when_removed_or_due() {
    assert_case("overlay", "markers");
    note_asserted(
        "plugins.overlay.markers-are-kept-with-what-they-mark-and-go-when-removed-or-due",
    );
}

fn an_image_shows_a_png_from_the_package_or_one_fetched() {
    assert_case("ui", "image");
    note_asserted("plugins.ui.an-image-shows-a-png-from-the-package-or-one-fetched");
}

fn requests_reach_only_the_listed_domains_over_https() {
    assert_case("core", "net");
    assert_case("core", "net-unnamed");
    note_asserted("plugins.net.requests-reach-only-the-listed-domains-over-https");
}

fn a_published_policy_sets_each_domains_rule_and_denies_the_rest() {
    assert_case("core", "policy");
    note_asserted("plugins.policy.a-published-policy-sets-each-domains-rule-and-denies-the-rest");
}

fn a_move_turns_toward_the_place_runs_and_stops_within_range() {
    assert_case("nav", "move-to");
    assert_case("nav", "replaced");
    note_asserted("plugins.nav.a-move-turns-toward-the-place-runs-and-stops-within-range");
}

fn movement_without_a_gesture_needs_its_domain_and_the_worlds_leave() {
    assert_case("nav", "automated");
    note_asserted("plugins.nav.movement-without-a-gesture-needs-its-domain-and-the-worlds-leave");
}

fn a_follow_holds_within_range_until_stopped() {
    assert_case("nav", "follow");
    note_asserted("plugins.nav.a-follow-holds-within-range-until-stopped");
}

fn a_held_motion_presses_a_movement_control_for_the_time_asked() {
    assert_case("nav", "motion");
    note_asserted("plugins.nav.a-held-motion-presses-a-movement-control-for-the-time-asked");
}

fn a_jump_faces_its_heading_charges_for_the_time_asked_and_leaps_the_way_held() {
    assert_case("nav", "jump");
    note_asserted(
        "plugins.nav.a-jump-faces-its-heading-charges-for-the-time-asked-and-leaps-the-way-held",
    );
}

fn a_path_move_runs_through_its_points_with_the_forward_key() {
    assert_case("nav", "move-along");
    note_asserted("plugins.nav.a-path-move-runs-through-its-points-with-the-forward-key");
}

fn a_move_chained_on_arrival_keeps_the_run_lock() {
    assert_case("nav", "move-chain");
    note_asserted("plugins.nav.a-move-chained-on-arrival-keeps-the-run-lock");
}

fn a_vtank_route_is_walked_point_by_point() {
    assert_case("nav", "route");
    note_asserted("plugins.nav.a-vtank-route-is-walked-point-by-point");
}

fn a_journey_reaches_a_dungeon_through_the_portal_that_leads_there() {
    assert_case("nav", "journey");
    note_asserted("plugins.nav.a-journey-reaches-a-dungeon-through-the-portal-that-leads-there");
}

fn a_refused_portal_is_learned_and_the_journey_planned_again() {
    assert_case("nav", "journey-refused");
    note_asserted("plugins.nav.a-refused-portal-is-learned-and-the-journey-planned-again");
}

fn a_journey_a_creature_stops_says_which_creature() {
    assert_case("nav", "journey-creature");
    note_asserted("plugins.nav.a-journey-creatures-stop-says-which-and-does-not-go-back-and-forth");
}

fn a_plan_answers_the_journey_without_moving() {
    assert_case("nav", "journey-plan");
    note_asserted("plugins.nav.a-plan-answers-the-journey-without-moving");
}

fn a_walking_route_goes_round_walls_and_through_doors_and_a_line_of_sight_stops_at_them() {
    assert_case("nav", "path");
    note_asserted(
        "plugins.nav.a-walking-route-goes-round-walls-and-through-doors-and-a-line-of-sight-stops-at-them",
    );
}

fn a_journey_needs_its_domain_and_ends_when_stopped_or_interrupted() {
    assert_case("nav", "journey-automated");
    assert_case("nav", "journey-stop");
    note_asserted("plugins.nav.a-journey-needs-its-domain-and-ends-when-stopped-or-interrupted");
}

fn a_journey_is_drawn_until_the_plugin_hides_it() {
    assert_case("overlay", "journey");
    assert_case("overlay", "journey-hidden");
    note_asserted("plugins.overlay.a-journey-is-drawn-until-the-plugin-hides-it");
}

fn a_plugin_is_active_only_in_the_parts_of_the_session_it_names() {
    assert_case("pregame", "contexts");
    note_asserted("plugins.pregame.a-plugin-is-active-only-in-the-parts-of-the-session-it-names");
}

fn a_plugin_picks_a_character_and_retries_a_refused_entry() {
    assert_case("pregame", "auto-login");
    note_asserted("plugins.pregame.a-plugin-picks-a-character-and-retries-a-refused-entry");
}

fn a_plugins_log_out_can_leave_a_notice_on_the_character_screen() {
    assert_case("pregame", "logout-notice");
    note_asserted("plugins.pregame.a-plugins-log-out-can-leave-a-notice-on-the-character-screen");
}

fn a_world_that_denies_session_control_refuses_a_plugins_entry() {
    assert_case("pregame", "denied");
    note_asserted("plugins.pregame.a-world-that-denies-session-control-refuses-a-plugins-entry");
}

/// A world that publishes no policy allows every kind of automation, with a gesture or without,
/// and session control too: a plugin hears so, and a published policy that names none denies them.
fn a_plugin_that_names_no_permission_may_do_what_each_covers() {
    core(
        "unasked",
        "plugins.permissions.a-plugin-that-names-no-permission-may-do-what-each-covers",
    );
}

fn a_world_with_no_policy_allows_every_kind_of_automation() {
    let mut run = PluginRun::new();
    let open = run.host().policy().clone();
    assert!(!open.published);
    for d in pyreal_plugin_api::AutoDomain::ALL {
        assert!(open.allows(d, false), "{d:?} without a gesture");
    }
    assert!(open.allows_session(false));
    let closed = pyreal_plugin_api::WorldPolicy::published(std::collections::BTreeMap::new());
    for d in pyreal_plugin_api::AutoDomain::ALL {
        assert!(!closed.allows(d, true), "{d:?} denied when not named");
    }
    note_asserted("plugins.policy.a-world-with-no-policy-allows-every-kind-of-automation");
}

/// Two clients on one bus, each with the peers case loaded: a message the leader sends reaches
/// the follower's copy with the leader's character, and not the leader's own; a third client
/// beyond a world's cap of one is not heard, and one client heard before and after its character
/// enters the world counts once.
fn a_plugin_hears_its_copies_in_the_other_clients() {
    use pyreal_plugin_host::LocalBus;
    let dir = pyreal_testkit::conformance::workspace_root()
        .join(CASES_DIR)
        .join("peers")
        .join("echo");
    let bus = LocalBus::new();
    let client = |name: &str, cap: Option<u32>| {
        let mut run = PluginRun::new().with_peers(Box::new(bus.endpoint()));
        if let Some(c) = cap {
            let mut p = pyreal_plugin_api::WorldPolicy::unpublished();
            p.peers_local = Some(c);
            run.host().set_world_policy(p);
        }
        run.load(read_package(&dir));
        run.scripted_world(name, Vec::new());
        run
    };
    let mut leader = client("Leader", None);
    let mut follower = client("Follower", Some(1));
    let mut third = client("Third", None);
    leader.type_line("/hello");
    third.type_line("/hello");
    for run in [&mut leader, &mut follower, &mut third] {
        run.advance(0.2);
    }
    let heard = follower.console("conformance.peers");
    assert_eq!(
        heard,
        ["heard\tLeader\tgreet\t1\tLeader"],
        "the follower hears the leader, and not the third client beyond its world's cap of one"
    );
    assert_eq!(
        leader.console("conformance.peers"),
        ["heard\tThird\tgreet\t1\tThird"],
        "the leader hears the third client, never itself"
    );
    // One client heard before its character is in the world (no name yet) and again once it is,
    // is one client and not two: within a cap of one, both are heard.
    let mut capped = client("Capped", Some(1));
    let mut one = bus.endpoint();
    use pyreal_plugin_host::PluginPeers as _;
    for from in ["", "Late"] {
        one.send(&pyreal_plugin_host::PeerMessage {
            from: from.into(),
            plugin: "conformance.peers".into(),
            channel: "greet".into(),
            data: "{\"n\":1}".into(),
            client: String::new(),
        });
    }
    capped.advance(0.2);
    let heard = capped.console("conformance.peers");
    assert_eq!(
        heard.len(),
        2,
        "one client, heard twice within a cap of one: {heard:?}"
    );
    // The case's name, for the census of cases: "echo".
    note_asserted("plugins.peers.a-plugin-hears-its-copies-in-the-other-clients");
}

/// The test plugins the scenarios load as inputs.
fn fixtures() -> std::path::PathBuf {
    pyreal_testkit::conformance::workspace_root().join("pyreal/testkit/tests/fixtures/plugins")
}

/// Plugins found as a fresh install finds them: each listed disabled and none loaded;
/// one enabled by command loads and answers its own command; the panel lists the rest disabled,
/// and its Enable loads the one chosen.
fn a_found_plugin_is_listed_off_until_the_player_ticks_it() {
    let found: Vec<Package> = ["xp-meter", "found-one", "found-two"]
        .iter()
        .map(|f| read_package(&fixtures().join(f)))
        .collect();
    let mut run = PluginRun::new().with_found(found);
    run.scripted_world("Tester", Vec::new());
    run.advance(0.5);
    assert!(
        run.host().plugins().is_empty(),
        "none loaded: {:?}",
        run.host().plugins()
    );
    run.type_line("/plugin list");
    run.advance(0.2);
    let printed = run.printed();
    for id in ["network.dereth.xpmeter", "test.found.one", "test.found.two"] {
        assert!(
            printed
                .iter()
                .any(|l| l.contains(id) && l.contains(&format!("disabled (/plugin enable {id})"))),
            "{id} listed disabled: {printed:#?}"
        );
    }
    run.type_line("/plugin enable network.dereth.xpmeter");
    run.advance(0.5);
    run.type_line("/xp");
    run.advance(0.2);
    let loaded: Vec<String> = run.host().plugins().into_iter().map(|p| p.id).collect();
    assert_eq!(loaded, ["network.dereth.xpmeter"]);
    assert!(
        run.printed()
            .iter()
            .any(|l| l.starts_with("XP this session:")),
        "{:#?}",
        run.printed()
    );
    // The panel: the loaded plugin first, then the two that are disabled; Found One enabled by
    // its button.
    run.type_line("/plugin");
    run.advance(0.2);
    let panel = run
        .host()
        .window("dereth.plugins", "panel")
        .map(|w| w.tree.dump())
        .unwrap_or_default();
    assert!(
        panel.contains(r#""text":"\"Found One\""},"0.3.0","disabled"]"#)
            && panel.contains("\"Enable\""),
        "{panel}"
    );
    let row = 1
        + 1
        + run
            .host()
            .found()
            .iter()
            .filter(|b| !b.on)
            .position(|b| b.id == "test.found.one")
            .expect("listed");
    run.host()
        .ui_input(
            "dereth.plugins",
            "panel",
            pyreal_plugin_host::UiInput::Select {
                node: "plugins".into(),
                rows: vec![i64::try_from(row).expect("small")],
                column: None,
            },
        )
        .expect("chosen");
    run.host()
        .ui_input(
            "dereth.plugins",
            "panel",
            pyreal_plugin_host::UiInput::Click {
                node: "enable".into(),
            },
        )
        .expect("clicked");
    run.advance(0.5);
    let loaded: Vec<String> = run.host().plugins().into_iter().map(|p| p.id).collect();
    assert_eq!(loaded, ["network.dereth.xpmeter", "test.found.one"]);
    assert!(run
        .host()
        .found()
        .iter()
        .all(|b| b.on == (b.id == "network.dereth.xpmeter" || b.id == "test.found.one")));
    note_asserted("plugins.load.a-found-plugin-is-listed-off-until-the-player-ticks-it");
}

fn a_plugin_fights_through_the_combat_controls() {
    assert_case("automation", "combat");
    note_asserted("plugins.automation.a-plugin-fights-through-the-combat-controls");
}

fn a_player_killers_automation_stops_where_the_world_says() {
    assert_case("automation", "pk");
    note_asserted("plugins.automation.a-player-killers-automation-stops-where-the-world-says");
}

fn read_parity_limits_a_search_to_the_radar_and_the_pack() {
    assert_case("automation", "parity");
    note_asserted("plugins.automation.read-parity-limits-a-search-to-the-radar-and-the-pack");
}

fn a_meta_runs_its_states_rules_on_a_timer() {
    assert_case("automation", "meta");
    note_asserted("plugins.automation.a-meta-runs-its-states-rules-on-a-timer");
}

fn portal_space_and_death_are_heard_in_order() {
    assert_case("automation", "portal-death");
    note_asserted("plugins.automation.portal-space-and-death-are-heard-in-order");
}

fn a_watchdog_moves_a_still_meta_on() {
    assert_case("automation", "watchdog");
    note_asserted("plugins.automation.a-watchdog-moves-a-still-meta-on");
}

fn expressions_evaluate_in_vtanks_language() {
    assert_case("automation", "expressions");
    note_asserted("plugins.automation.expressions-evaluate-in-vtanks-language");
}

fn a_vtank_meta_file_imports_and_runs_in_vtanks_order() {
    assert_case("automation", "met-import");
    assert_case("automation", "meta-once");
    note_asserted("plugins.automation.a-vtank-meta-file-imports-and-runs-in-vtanks-order");
}

fn a_vtank_meta_file_read_as_data_writes_back_as_vtank_writes_it() {
    assert_case("automation", "met-write");
    note_asserted(
        "plugins.automation.a-vtank-meta-file-read-as-data-writes-back-as-vtank-writes-it",
    );
}

fn stopping_and_letting_go_are_always_allowed() {
    assert_case("automation", "let-go");
    note_asserted("plugins.automation.stopping-and-letting-go-are-always-allowed");
}

fn stopping_an_attack_cancels_it_and_fails_its_promise() {
    assert_case("automation", "combat-stop");
    note_asserted("plugins.automation.stopping-an-attack-cancels-it-and-fails-its-promise");
}

/// The test suite's compiled plugin (the XP Meter compiled from Rust to WebAssembly) and the Lua
/// XP Meter, loaded together over a recorded session, answer their commands (`/xpc` and `/xp`)
/// with the same line and show the same total in their windows.
fn a_compiled_plugin_counts_what_the_same_lua_plugin_counts() {
    let mut run = PluginRun::new();
    run.load(read_package(&fixtures().join("xp-meter")));
    run.load(read_package(&compiled_fixture().join("package")));
    run.login("long-solo-play", Some("+Aldric"));
    run.advance(1050.0);
    // Both asked in the same frame, so both measure the rate at the same moment.
    run.type_line("/xp");
    run.type_line("/xpc");
    run.advance(0.5);
    let answers: Vec<String> = run
        .printed()
        .into_iter()
        .filter(|l| l.starts_with("XP this session:"))
        .collect();
    assert_eq!(answers.len(), 2, "{:?}", run.printed());
    assert!(
        answers[0].starts_with("XP this session: 23,651 in "),
        "{}",
        answers[0]
    );
    assert_eq!(answers[0], answers[1]);
    let ui = run.ui_dump();
    assert_eq!(
        ui.matches("text=\"23,651\"").count(),
        2,
        "both windows show the total:\n{ui}"
    );
    note_asserted("plugins.packages.a-compiled-plugin-counts-what-the-same-lua-plugin-counts");
}

/// The compiled plugin the tests run: its package and the Rust crate it is built from.
fn compiled_fixture() -> std::path::PathBuf {
    pyreal_testkit::conformance::workspace_root()
        .join("pyreal/testkit/tests/fixtures/compiled-plugin")
}

fn the_players_own_movement_ends_a_plugins_movement_and_comes_first() {
    assert_case("nav", "player-first");
    assert_case("nav", "player-yield");
    note_asserted("plugins.nav.the-players-own-movement-ends-a-plugins-movement-and-comes-first");
}

fn a_plugins_movement_gives_way_when_the_server_takes_control() {
    assert_case("nav", "server-control");
    note_asserted("plugins.nav.a-plugins-movement-gives-way-when-the-server-takes-control");
}

fn an_unloaded_or_suspended_plugin_lets_go_of_the_character() {
    assert_case("nav", "released");
    assert_case("nav", "suspended");
    assert_case("automation", "attack-released");
    note_asserted("plugins.nav.an-unloaded-or-suspended-plugin-lets-go-of-the-character");
}

fn an_attack_settles_on_what_the_server_does_with_it() {
    assert_case("automation", "attack-outcomes");
    note_asserted("plugins.automation.an-attack-settles-on-what-the-server-does-with-it");
}

fn an_attacks_swing_goes_only_at_its_target() {
    assert_case("automation", "attack-target");
    note_asserted("plugins.automation.an-attacks-swing-goes-only-at-its-target");
}

fn a_plugin_crafts_by_the_worlds_recipe_answer_and_answers_its_own_craft_question() {
    assert_case("automation", "craft");
    note_asserted("plugins.automation.a-plugin-crafts-by-the-worlds-recipe-answer-and-answers-its-own-craft-question");
}

fn a_plugin_answers_the_question_after_its_own_give_or_use() {
    assert_case("automation", "confirm");
    note_asserted("plugins.automation.a-plugin-answers-the-question-after-its-own-give-or-use");
}

fn a_heal_is_its_own_domain_and_a_debuff_is_cast_once_per_target() {
    assert_case("automation", "heal-debuff");
    note_asserted(
        "plugins.automation.a-heal-is-its-own-domain-and-a-debuff-is-cast-once-per-target",
    );
}

fn beneficial_spells_on_another_character_are_their_own_domain() {
    assert_case("automation", "support");
    note_asserted("plugins.automation.beneficial-spells-on-another-character-are-their-own-domain");
}

fn a_cast_with_no_target_takes_the_selections_domain() {
    assert_case("automation", "cast-no-target");
    note_asserted("plugins.automation.a-cast-with-no-target-takes-the-selections-domain");
}

/// A package carrying a `plugin.sig` file loads as any other: the file is just a file in it, read
/// by no one, whatever it holds.
fn a_package_loads_whatever_signature_file_it_carries() {
    let with = |text: &str| {
        let mut p = read_package(&fixtures().join("xp-meter"));
        p.files
            .insert("plugin.sig".into(), text.as_bytes().to_vec());
        p
    };
    let mut run = PluginRun::new();
    run.load(with("key = \"00\"\nsignature = \"00\"\n"));
    let listed = run.host().plugins();
    assert_eq!(listed.len(), 1, "{:?}", run.printed());
    assert_eq!(listed[0].status, "running");
    run.host().request_unload("network.dereth.xpmeter");
    run.frame();
    run.load(with("not even TOML"));
    assert_eq!(run.host().plugins().len(), 1, "{:?}", run.printed());
    note_asserted("plugins.packages.a-package-loads-whatever-signature-file-it-carries");
}

// The `#[test]` beside each, which runs it and checks its declaration.

fn a_plugin_reads_each_message_decoded_and_can_send_none() {
    core(
        "messages",
        "plugins.messages.a-plugin-reads-each-message-decoded-and-can-send-none",
    );
}

fn a_plugin_hears_objects_change_and_move_and_finds_them_by_their_properties() {
    core(
        "objects",
        "plugins.objects.a-plugin-hears-objects-change-and-move-and-finds-them-by-their-properties",
    );
}

/// A life stone on the ground, created once and then sent again with the same instance while the
/// client holds it, as a server does when the player comes back after it forgot the stone: a
/// plugin reads it as loose in the world each time, with no container, wielder or slot, finds it
/// by that, and hears no change to any of them.
fn an_object_sent_again_while_held_is_still_loose_in_the_world() {
    use pyreal_client_model::RecordingSink;
    use pyreal_primitives::{ObjectId, ServerTime};
    use pyreal_protocol::objects::ObjectCreatePayload;
    use pyreal_protocol::types::{physicsdesc, PositionWire};

    const STONE: u32 = 0x7000_0301;
    const MAIN: &str = r#"
on("world.object_changed", function(e)
	print("changed", table.concat(e.changed, ","))
end)
commands.add("check", "is the stone loose in the world", function()
	local loose = game.world:find(function(o) return o.container == nil and o.wielder == nil end)
	local found = false
	for _, o in ipairs(loose) do
		found = found or o.id == 0x70000301
	end
	local o = game.world:get(0x70000301)
	print("stone", tostring(o.container), tostring(o.wielder), tostring(o.slot), found,
		#game.world:find({ container = 0 }), #game.world:find({ wielder = 0 }))
end)
"#;
    let stone = || {
        let mut p = ObjectCreatePayload {
            id: ObjectId(STONE),
            ..ObjectCreatePayload::default()
        };
        p.wdesc.name = "Life Stone".into();
        p.physicsdesc.bitfield |= physicsdesc::flags::POSITION;
        p.physicsdesc.position = Some(PositionWire {
            objcell_id: 0xA9B4_0021,
            frame: pyreal_protocol::types::Frame::default(),
        });
        p.physicsdesc.timestamps.instance = 1;
        p
    };
    let mut run = PluginRun::new();
    run.load(Package {
        origin: "stone".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.stone\"\nname = \"Stone\"\nversion = \"1.0.0\"\napi = \"0.7\"\n"
                    .to_vec(),
            ),
            ("main.lua".to_owned(), MAIN.as_bytes().to_vec()),
        ]
        .into(),
    });
    run.scripted_world("Tester", Vec::new());
    run.advance(0.5);
    let mut sink = RecordingSink::default();
    run.world_mut()
        .create_or_merge(&stone(), ServerTime(1.0), &mut sink)
        .expect("the stone is created");
    run.advance(0.5);
    run.type_line("/check");
    run.advance(0.5);
    assert!(
        run.world_mut()
            .create_or_merge(&stone(), ServerTime(30.0), &mut sink)
            .is_err(),
        "the second create merges into the stone the client holds"
    );
    run.advance(0.5);
    run.type_line("/check");
    run.advance(0.5);
    assert_eq!(
        run.console("test.stone"),
        [
            "stone\tnil\tnil\tnil\ttrue\t0\t0",
            "stone\tnil\tnil\tnil\ttrue\t0\t0"
        ],
        "the stone, created and then sent again"
    );
    note_asserted("plugins.objects.an-object-sent-again-while-held-is-still-loose-in-the-world");
}

fn a_plugin_reads_the_characters_fellowship_titles_augmentations_bars_and_options() {
    use pyreal_protocol::social::{
        CharacterTitlesMessage, Fellow, Fellowship, FellowshipFullUpdate, FellowshipLocks,
    };
    let main = r#"
on("character.fellowship", function(e)
	print("fellowship", e.change, e.name, #e.members)
end)
commands.add("show", "the character", function()
	local f = game.player.fellowship
	local fellow = f.members[2]
	print("members", #f.members, f.name, f.leader == game.player.id, f.share_xp)
	print("fellow", fellow.name, fellow.level, fellow.health.current, fellow.health.max, fellow.mana.max)
	print("fellow health", game.world:get(fellow.id) == nil)
	local t = game.player.titles
	print("titles", t.current, #t.list)
	local a = game.player.augmentations
	print("augmentations", a.increased_carrying_capacity, a.bonus_xp, a.stat)
	local bars = game.player.spell_bars
	print("bars", #bars, #bars[1], bars[1][1], bars[2][1])
	local o = game.player.options
	print("options", type(o.auto_repeat_attack), o.view_combat_target ~= nil)
	print("attributes", #game.player.attributes, game.player.attributes[1].name)
	print("allegiance", game.player.allegiance, #game.player.quests)
end)
"#;
    let package = Package {
        origin: "character".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.character\"\nname = \"Character\"\nversion = \"1.0.0\"\napi = \"0.6\"\n"
                    .to_vec(),
            ),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    };
    let mut run = PluginRun::new();
    run.load(package);
    run.scripted_world("Tester", Vec::new());
    run.advance(0.5);
    let me = pyreal_testkit::plugins::SCRIPTED_PLAYER;
    let fellow = |name: &str, level: u32, health: u32| Fellow {
        name: name.into(),
        level,
        max_health: 100,
        max_stamina: 120,
        max_mana: 80,
        current_health: health,
        current_stamina: 120,
        current_mana: 80,
        ..Fellow::default()
    };
    run.server_says(&[
        pyreal_testkit::plugins::ui_event(&FellowshipFullUpdate(Fellowship {
            members: pyreal_protocol::archive::PackedHash {
                table_size: 16,
                entries: vec![
                    (me, fellow("Tester", 10, 100)),
                    (0x5000_0099, fellow("Friend", 12, 40)),
                ],
            },
            name: "Hunters".into(),
            leader: pyreal_primitives::ObjectId(me),
            share_xp: 1,
            even_xp_split: 0,
            open_fellow: 1,
            locked: 0,
            fellows_departed: pyreal_protocol::archive::PackedHash::default(),
            locks: FellowshipLocks::default(),
        })),
        pyreal_testkit::plugins::ui_event(&CharacterTitlesMessage {
            version: 1,
            display_title: 7,
            titles: vec![7, 12, 30],
        }),
    ]);
    {
        use pyreal_client_model::{StatKey, StatType, StatValue};
        let w = run.world_mut();
        if let Some(q) = w.player_qualities_mut() {
            q.set(StatKey::new(StatType::Int, 230), StatValue::Int(1));
            q.set(StatKey::new(StatType::Int, 234), StatValue::Int(3));
        }
        w.player_system.spell_tabs = vec![vec![1, 2], vec![1133], Vec::new()];
    }
    run.type_line("/show");
    run.advance(0.5);
    assert_eq!(
        run.console("test.character"),
        [
            "fellowship\tjoined\tHunters\t2",
            "members\t2\tHunters\ttrue\ttrue",
            "fellow\tFriend\t12\t40\t100\t80",
            "fellow health\ttrue",
            "titles\t7\t3",
            "augmentations\t1\t3\tnil",
            "bars\t8\t2\t1\t1133",
            "options\tboolean\ttrue",
            "attributes\t6\tstrength",
            "allegiance\tnil\t0",
        ]
    );
    note_asserted(
        "plugins.character.a-plugin-reads-the-characters-fellowship-titles-augmentations-bars-and-options",
    );
}

fn utilitybelts_additions_to_the_expression_language_evaluate_as_documented() {
    assert_case("automation", "expressions-ub");
    note_asserted(
        "plugins.automation.utilitybelts-additions-to-the-expression-language-evaluate-as-documented",
    );
}

fn a_plugin_draws_lines_rings_squares_text_and_nametags_in_the_world() {
    assert_case("overlay", "shapes");
    note_asserted(
        "plugins.overlay.a-plugin-draws-lines-rings-squares-text-and-nametags-in-the-world",
    );
}

fn a_canvas_and_a_chart_draw_what_a_plugin_gives_them() {
    assert_case("ui", "canvas");
    note_asserted("plugins.ui.a-canvas-and-a-chart-draw-what-a-plugin-gives-them");
}

fn text_inputs_sliders_rich_list_cells_tooltips_and_toasts_work_as_declared() {
    assert_case("ui", "inputs");
    note_asserted(
        "plugins.ui.text-inputs-sliders-rich-list-cells-tooltips-and-toasts-work-as-declared",
    );
}

fn a_hotkey_runs_its_plugins_command_as_a_gesture() {
    assert_case("ui", "hotkeys");
    note_asserted("plugins.ui.a-hotkey-runs-its-plugins-command-as-a-gesture");
}

fn a_plugin_calls_a_service_another_plugin_offers() {
    let package = |id: &str, main: &str| Package {
        origin: id.into(),
        files: [
            (
                "plugin.toml".to_owned(),
                format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\napi = \"0.6\"\n")
                    .into_bytes(),
            ),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    };
    let provider = r#"
services.offer("double", function(args, call)
	return { twice = args.n * 2, from = call.from }
end)
services.offer("fail", function() error("no can do") end)
services.offer("private", function() return 1 end, { allow = { "test.nobody" } })
"#;
    let caller = r#"
commands.add("go", "call the services", function()
	task.spawn(function()
		local list = services.list()
		print("listed", #list)
		local r = await(services.call("test.provider", "double", { n = 21 }))
		print("double", r.twice, r.from)
		print("fail", pawait(services.call("test.provider", "fail")))
		print("private", pawait(services.call("test.provider", "private")))
		print("missing", pawait(services.call("test.provider", "nothing")))
		print("nobody", pawait(services.call("test.gone", "double")))
	end)
end)
"#;
    let mut run = PluginRun::new();
    run.load(package("test.provider", provider));
    run.load(package("test.caller", caller));
    run.scripted_world("Tester", Vec::new());
    run.advance(1.0);
    run.type_line("/go");
    run.advance(2.0);
    let console = run.console("test.caller");
    assert_eq!(
        console,
        [
            "listed\t2".to_owned(),
            "double\t42\ttest.caller".to_owned(),
            "fail\tfalse\ttest.provider: main.lua:5: no can do".to_owned(),
            "private\tfalse\tnot_allowed".to_owned(),
            "missing\tfalse\tno_service".to_owned(),
            "nobody\tfalse\tno_plugin".to_owned(),
        ],
        "{console:?}"
    );
    note_asserted("plugins.services.a-plugin-calls-a-service-another-plugin-offers");
}

fn a_file_the_player_picks_reaches_the_plugin_and_nothing_else_does() {
    let package = |id: &str, main: &str| Package {
        origin: id.into(),
        files: [
            (
                "plugin.toml".to_owned(),
                format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\napi = \"0.6\"\n")
                    .into_bytes(),
            ),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    };
    use pyreal_plugin_host::MemoryFiles;
    let main = r#"
commands.add("pick", "ask for a meta", function()
	task.spawn(function()
		local ok, f = pawait(files.import({ prompt = "a meta to run", extensions = { "met" } }))
		print("first", ok, ok and f.name or f, ok and #f.text or "")
		print("second", pawait(files.import({ prompt = "again" })))
	end)
end)
"#;
    let mut files = MemoryFiles::default();
    for (path, text) in [
        ("import/a.met", "abc"),
        ("import/b.nav", "xyz"),
        ("import/c.met", "12345"),
    ] {
        files.files.insert(
            ("dereth.plugins".into(), path.into()),
            text.as_bytes().to_vec(),
        );
    }
    let mut run = PluginRun::new().with_files(Box::new(files));
    run.load(package("test.picker", main));
    run.scripted_world("Tester", Vec::new());
    run.type_line("/pick");
    run.advance(0.5);
    let asked = run.host().question().expect("the client asks the player");
    assert_eq!(
        asked.picks,
        ["a.met", "c.met"],
        "the files the request takes"
    );
    run.answer(true, Some("c.met"));
    run.advance(0.5);
    run.answer(false, None);
    run.advance(0.5);
    assert_eq!(
        run.console("test.picker"),
        ["first\ttrue\tc.met\t5", "second\tfalse\trefused"]
    );
    assert_eq!(run.host().question(), None, "the question goes");
    note_asserted("plugins.files.a-file-the-player-picks-reaches-the-plugin-and-nothing-else-does");
}

fn a_plugin_hides_and_moves_the_games_panels_and_lets_go_when_it_unloads() {
    let package = |id: &str, main: &str| Package {
        origin: id.into(),
        files: [
            (
                "plugin.toml".to_owned(),
                format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\napi = \"0.6\"\n")
                    .into_bytes(),
            ),
            ("main.lua".to_owned(), main.as_bytes().to_vec()),
        ]
        .into(),
    };
    let main = r#"
commands.add("arrange", "move the panels", function()
	retail_ui.hide("radar")
	retail_ui.move("chat", 10, 400)
	retail_ui.set("toolbar", { hidden = false, x = 200, y = 0 })
	retail_ui.reset("toolbar")
	print("bad", pcall(retail_ui.hide, "minimap"))
end)
"#;
    // The conformance host draws no game panels; this run offers them.
    let mut run = PluginRun::with_config(|c| {
        c.capabilities
            .push(pyreal_plugin_api::HostCapability::RetailUi);
    });
    run.load(package("test.arranger", main));
    run.scripted_world("Tester", Vec::new());
    run.type_line("/arrange");
    run.advance(0.2);
    assert_eq!(
        run.retail_ui(),
        [
            "chat test.arranger hidden=- at=10,400",
            "radar test.arranger hidden=true at=-",
        ]
    );
    let bad = run.console("test.arranger");
    assert!(
        bad.len() == 1 && bad[0].starts_with("bad\tfalse"),
        "{bad:?}"
    );
    run.unload("test.arranger");
    assert!(run.retail_ui().is_empty(), "{:?}", run.retail_ui());
    note_asserted(
        "plugins.ui.a-plugin-hides-and-moves-the-games-panels-and-lets-go-when-it-unloads",
    );
}

fn a_mark_may_stay_on_top_of_what_stands_in_front_and_nametags_keep_to_the_nearest() {
    assert_case("overlay", "depth");
    note_asserted(
        "plugins.overlay.a-mark-may-stay-on-top-of-what-stands-in-front-and-nametags-keep-to-the-nearest",
    );
}

/// The spec's case, and on a host that tells no presses on its map: there a plugin's listening
/// for them is refused, and a press reaches no one.
fn a_press_on_the_map_is_heard_where_it_falls() {
    use pyreal_client_contract::panels::map::{MapButton, MapClick};
    assert_case("overlay", "map-click");
    let mut run = PluginRun::with_config(|c| {
        c.capabilities
            .retain(|c| *c != pyreal_plugin_api::HostCapability::MapClicks);
    });
    run.load(Package {
        origin: "deaf".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.deaf\"\nname = \"Deaf\"\nversion = \"1.0.0\"\napi = \"0.7\"\n"
                    .to_vec(),
            ),
            (
                "main.lua".to_owned(),
                b"print(pcall(on, 'map.clicked', function() print('heard') end))\n".to_vec(),
            ),
        ]
        .into(),
    });
    run.scripted_world("Tester", Vec::new());
    run.map_click(&MapClick {
        ns: 42.3,
        ew: 33.8,
        button: MapButton::Left,
        ctrl: false,
        shift: false,
        alt: false,
    });
    let said = run.console("test.deaf");
    assert!(
        said.len() == 1 && said[0].starts_with("false") && said[0].contains("map.clicks"),
        "the listening is refused, and the press heard by no one: {said:?}"
    );
    note_asserted("plugins.overlay.a-press-on-the-map-is-heard-where-it-falls");
}

/// The cases about an entry's time budget run at the host's own budget, timed as each entry runs:
/// the runaway plugin is stopped by it until it is suspended, in a small part of the time one
/// unhurried entry may take (an unhurried run of the case takes three of those).
#[test]
fn a_budget_case_stops_its_runaway_plugin_at_the_hosts_own_budget() {
    use pyreal_testkit::conformance::BUDGET_CASES;
    use pyreal_testkit::plugins::UNHURRIED_BUDGET_MS;
    assert!(!BUDGET_CASES.is_empty());
    for c in BUDGET_CASES {
        let (profile, name) = c.split_once('/').expect("a budget case is profile/case");
        let started = std::time::Instant::now();
        let out = assert_case(profile, name);
        let took = started.elapsed();
        assert_eq!(out.status, "suspended", "{c}");
        assert!(
            took.as_secs_f64() * 1000.0 < UNHURRIED_BUDGET_MS,
            "{c} took {took:?}: its entries ran unhurried"
        );
    }
}

/// Every other run gives an entry far longer than the host's own budget: a handler that works for
/// many of the host's budgets runs to its end, and the plugin is not faulted for it.
#[test]
fn a_run_lets_an_entry_run_far_past_the_hosts_own_budget() {
    let mut run = PluginRun::new();
    run.load(Package {
        origin: "long".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.long\"\nname = \"Long\"\nversion = \"1.0.0\"\napi = \"0.4\"\ncontexts = [\"pregame\", \"world\"]\n"
                    .to_vec(),
            ),
            (
                "main.lua".to_owned(),
                b"task.after(100, function()\n\tlocal n = 0\n\tfor j = 1, 2000000 do n = n + j end\n\tprint(\"done\", n)\nend)\n"
                    .to_vec(),
            ),
        ]
        .into(),
    });
    run.advance(0.5);
    assert_eq!(run.console("test.long"), ["done\t2000001000000"]);
    assert_eq!(run.status("test.long"), "running");
}

/// The spec's event table and the events the host delivers are the same list, in the same order.
#[test]
fn the_specs_event_table_is_the_list_the_host_delivers() {
    let path = pyreal_testkit::conformance::workspace_root().join("docs/plugins/events.md");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let documented: Vec<&str> = text
        .lines()
        .filter_map(|l| l.strip_prefix("| `"))
        .filter_map(|l| l.split_once('`').map(|(name, _)| name))
        .collect();
    let implemented: Vec<&str> = pyreal_plugin_api::event::EVENTS
        .iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(
        documented, implemented,
        "docs/plugins/events.md's table against the host's events"
    );
}

/// The compiled-plugin interface (WIT) and the Luau definitions in the spec are what the API's
/// schema generates, and each Lua function the schema names is a function of the Lua API.
/// `PYREAL_TEST_GOLDEN=1` rewrites the two files.
#[test]
fn the_wit_interface_and_the_luau_definitions_are_what_the_schema_generates() {
    use pyreal_plugin_api::schema;
    let root = pyreal_testkit::conformance::workspace_root();
    for (file, text) in [
        (
            "docs/plugins/wit/dereth-plugin.wit",
            schema::wit(pyreal_plugin_api::Game::Dereth),
        ),
        (
            "docs/plugins/dereth.d.luau",
            schema::luau_definitions(pyreal_plugin_api::Game::Dereth),
        ),
    ] {
        let path = root.join(file);
        if pyreal_testkit::golden::rewriting() {
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
            std::fs::write(&path, &text).expect("written");
            continue;
        }
        let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            on_disk == text,
            "{file} is not what the schema generates; PYREAL_TEST_GOLDEN=1 rewrites it"
        );
    }
    let mut main: String = schema::OPS
        .iter()
        .filter_map(|o| o.lua)
        .map(|l| format!("assert(type({l}) == \"function\", \"{l}\")\n"))
        .collect();
    main.push_str("print(\"all there\")\n");
    let package = Package {
        origin: "schema".into(),
        files: [
            (
                "plugin.toml".to_owned(),
                b"id = \"test.schema\"\nname = \"Schema\"\nversion = \"1.0.0\"\napi = \"0.4\"\n"
                    .to_vec(),
            ),
            ("main.lua".to_owned(), main.into_bytes()),
        ]
        .into(),
    };
    let mut run = PluginRun::new();
    run.load(package);
    run.frame();
    assert_eq!(run.console("test.schema"), ["all there"]);
}

/// The spec's plugin reference (`docs/plugins/reference/`) is what the plugin interface's code
/// generates: the host operations, the permissions, the host capabilities, the UI node kinds and
/// the host's limits. `PYREAL_TEST_GOLDEN=1` rewrites the pages.
#[test]
fn the_plugin_reference_is_what_the_code_generates() {
    use pyreal_testkit::plugin_reference::{pages, REFERENCE_DIR};
    let dir = pyreal_testkit::conformance::workspace_root().join(REFERENCE_DIR);
    for (file, text) in pages() {
        let path = dir.join(file);
        if pyreal_testkit::golden::rewriting() {
            std::fs::create_dir_all(&dir).expect("the folder");
            std::fs::write(&path, &text).expect("written");
            continue;
        }
        let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            on_disk == text,
            "{REFERENCE_DIR}/{file} is not what the code generates; PYREAL_TEST_GOLDEN=1 rewrites it"
        );
    }
}

/// The compiled test plugin's `plugin.wasm` was built from the sources beside it: the source hash
/// the author's tool wrote into it is the hash of the crate's files as they are. Rebuild it with
/// the Dereth project's plugin tool: `dereth-plugin build <source> <package>`.
#[test]
fn the_compiled_test_plugins_module_is_built_from_its_sources() {
    use pyreal_plugin_host::source;
    let root = compiled_fixture();
    let wasm = std::fs::read(root.join("package/plugin.wasm")).expect("the module");
    // The component's own sections: an id, a LEB128 size and the payload; a custom one (id 0)
    // starts with its LEB128-sized name.
    let leb = |b: &[u8], at: &mut usize| -> usize {
        let (mut n, mut shift) = (0usize, 0);
        loop {
            let byte = b[*at];
            *at += 1;
            n |= usize::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return n;
            }
            shift += 7;
        }
    };
    let mut at = 8;
    let mut claimed = None;
    while at < wasm.len() {
        let id = wasm[at];
        at += 1;
        let size = leb(&wasm, &mut at);
        let end = at + size;
        if id == 0 {
            let mut p = at;
            let n = leb(&wasm, &mut p);
            if &wasm[p..p + n] == source::SOURCE_SECTION.as_bytes() {
                claimed = Some(String::from_utf8_lossy(&wasm[p + n..end]).into_owned());
            }
        }
        at = end;
    }
    let krate = root.join("source");
    let mut files = std::collections::BTreeMap::new();
    let mut stack = vec![std::path::PathBuf::new()];
    while let Some(rel) = stack.pop() {
        for e in std::fs::read_dir(krate.join(&rel)).expect("the crate") {
            let e = e.expect("an entry");
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || (rel.as_os_str().is_empty() && name == "target") {
                continue;
            }
            let path = rel.join(&name);
            if e.file_type().expect("a type").is_dir() {
                stack.push(path);
            } else {
                let key = path
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                files.insert(key, std::fs::read(krate.join(&path)).expect("a file"));
            }
        }
    }
    assert_eq!(
        claimed.as_deref(),
        Some(source::hex(&source::source_hash(&files)).as_str()),
        "the compiled test plugin's plugin.wasm is not built from its source as it is"
    );
}

/// The conformance cases Pyreal leaves out, and why: features held back from the 0.16 port so
/// RynthSuite's movement is not changed, and path looks Pyreal does not draw yet.
const LEFT_OUT: &[(&str, &str)] = &[
    (
        "nav/move-steer",
        "held back: move-steer changes how a plugin's movement steers",
    ),
    ("nav/diagonal", "held back: a jump paired with a direction"),
    (
        "nav/journey-door",
        "Pyreal's travel does not say which door stopped a journey",
    ),
];

/// Every conformance case in the folders passes on the driver, or is skipped for a host it cannot
/// be, but those Pyreal leaves out ([`LEFT_OUT`]): a case nobody runs is a claim nobody checks.
#[test]
fn every_conformance_case_passes_on_the_driver() {
    use pyreal_testkit::conformance::{cases, profiles, run, Verdict};
    let mut failed = Vec::new();
    let mut seen = Vec::new();
    for profile in profiles() {
        for c in cases(&profile) {
            let id = format!("{profile}/{}", c.name);
            if LEFT_OUT.iter().any(|(l, _)| *l == id) {
                seen.push(id);
                continue;
            }
            match &run(&c).verdict {
                Verdict::Fail(why) => failed.push(format!("{id}: {}", why.join("; "))),
                Verdict::Skip(why) => eprintln!("skipped {id}: {why}"),
                Verdict::Pass => {}
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert_eq!(
        seen.len(),
        LEFT_OUT.len(),
        "a case left out is not there: {seen:?}"
    );
}
