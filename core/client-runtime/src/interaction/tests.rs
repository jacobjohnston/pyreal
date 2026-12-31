use super::*;

#[test]
fn launch_commands_are_refused_locally_and_later_eras_keep_their_actions() {
    use pyreal_primitives::era::EraId;
    for era in EraId::ALL {
        for command in [
            "@marketplace",
            "@mar",
            "@mp",
            "@pklite",
            "@pkarena",
            "@pklarena",
        ] {
            let mut game = pyreal_client_model::World::new();
            let mut inter = Interaction::new();
            inter.era_features = era.features();
            inter.queue(
                vec![],
                vec![UiRequest::ChatLine {
                    window: 8,
                    text: command.into(),
                }],
            );
            assert!(inter
                .run_ui_requests(&mut game, false, ServerTime(1.0))
                .is_empty());
            let requests = inter.take_pending_requests();
            let lines = game.scroll.drain();
            // The arena recalls came in January 2006, after February 2005.
            let arena = command.contains("arena");
            if era == EraId::Launch || (era == EraId::Infiltration && arena) {
                assert!(requests.is_empty(), "{command}");
                assert_eq!(lines.len(), 1, "{command}");
                assert_eq!(lines[0].window, 8);
                assert_eq!(lines[0].body, "This command is unavailable in this world.");
                assert_eq!(inter.stats.chat_commands_refused, 1);
            } else {
                assert!(lines.is_empty(), "{command}: {lines:?}");
                assert_eq!(requests.len(), 1, "{command}");
                assert!(matches!(
                    requests[0],
                    Request::TeleToMarketplace(_)
                        | Request::EnterPkLite(_)
                        | Request::TeleToPkArena(_)
                        | Request::TeleToPklArena(_)
                ));
            }
        }
    }
}

/// A world speaking the 1999 protocol refuses the commands its server does not take, squelches
/// only whole characters, and sends `@friends` to the server by name.
#[test]
fn a_1999_world_refuses_what_its_server_does_not_take() {
    use pyreal_primitives::era::EraId;
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    inter.era_features = EraId::Launch.features();
    inter.wire_1999 = true;
    let line = |inter: &mut Interaction, game: &mut pyreal_client_model::World, text: &str| {
        inter.queue(
            vec![],
            vec![UiRequest::ChatLine {
                window: 1,
                text: text.into(),
            }],
        );
        inter.run_ui_requests(game, false, ServerTime(1.0));
    };
    for command in ["@afk", "@notell off", "@filter -tell", "@chat off"] {
        line(&mut inter, &mut game, command);
        assert!(inter.take_pending_requests().is_empty(), "{command}");
        assert_eq!(
            game.scroll
                .drain()
                .last()
                .map(|l| l.body.clone())
                .as_deref(),
            Some("This command is unavailable in this world."),
            "{command}"
        );
    }
    for command in ["@squelch -account Bravo", "@squelch -tell Bravo"] {
        line(&mut inter, &mut game, command);
        assert!(inter.take_pending_requests().is_empty(), "{command}");
        assert_eq!(
            game.scroll
                .drain()
                .last()
                .map(|l| l.body.clone())
                .as_deref(),
            Some(chat::SQUELCH_1999_REFUSAL),
            "{command}"
        );
    }
    line(&mut inter, &mut game, "@squelch Bravo");
    assert!(matches!(
        inter.take_pending_requests().as_slice(),
        [Request::ModifyCharacterSquelch(_)]
    ));
    line(&mut inter, &mut game, "@friends remove Bravo");
    let requests = inter.take_pending_requests();
    assert!(
        matches!(requests.as_slice(), [Request::SocialSendFriendsCommand(m)] if m.cmd == 2 && m.player == "Bravo"),
        "{requests:?}"
    );

    // The same lines on a Launch world over the later wire go out as before.
    inter.wire_1999 = false;
    line(&mut inter, &mut game, "@afk");
    assert_eq!(inter.take_pending_requests().len(), 1);
}

/// A typed admin line goes to a 1999 world's server in its own form, and one it has nothing for
/// is refused here.
#[test]
fn a_1999_world_takes_admin_lines_in_its_servers_form() {
    use pyreal_primitives::era::EraId;
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    inter.era_features = EraId::Launch.features();
    inter.wire_1999 = true;
    let mut say = |inter: &mut Interaction, text: &str| {
        inter.queue(
            vec![],
            vec![UiRequest::ChatLine {
                window: 1,
                text: text.into(),
            }],
        );
        inter.run_ui_requests(&mut game, false, ServerTime(1.0));
        inter
            .take_pending_requests()
            .into_iter()
            .filter_map(|r| match r {
                Request::Talk(t) => Some(t.message),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        say(&mut inter, "@tele 37.3n,67.0w"),
        ["@teleto 37.3N 67.0W"]
    );
    assert_eq!(
        say(&mut inter, "@teleto Baron Lark"),
        ["@tele \"Baron Lark\""]
    );
    assert_eq!(say(&mut inter, "@tele Bravo"), ["@tele Bravo"]);
    assert_eq!(say(&mut inter, "@emuhelp"), ["@emuhelp"]);
    assert!(
        say(&mut inter, "@buff").is_empty(),
        "nothing the server has"
    );
    inter.wire_1999 = false;
    assert_eq!(say(&mut inter, "@tele 37.3n,67.0w"), ["@tele 37.3n,67.0w"]);
}

/// On a 1999 world `@g` is the server's general chat, the allegiance's information and hometown
/// recall are refused, and `@help` points at the server's own lists.
#[test]
fn a_1999_world_has_its_servers_general_chat_and_help() {
    use pyreal_primitives::era::EraId;
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    inter.era_features = EraId::Launch.features();
    inter.wire_1999 = true;
    let say = |inter: &mut Interaction, game: &mut pyreal_client_model::World, text: &str| {
        inter.queue(
            vec![],
            vec![UiRequest::ChatLine {
                window: 1,
                text: text.into(),
            }],
        );
        inter.run_ui_requests(game, false, ServerTime(1.0));
        let talk: Vec<String> = inter
            .take_pending_requests()
            .into_iter()
            .filter_map(|r| match r {
                Request::Talk(t) => Some(t.message),
                _ => None,
            })
            .collect();
        let last = game.scroll.drain().last().map(|l| l.body.clone());
        (talk, last)
    };
    assert_eq!(
        say(&mut inter, &mut game, "@g hello all").0,
        ["@g hello all"]
    );
    assert_eq!(say(&mut inter, &mut game, "@g_enable").0, ["@g_enable"]);
    for line in ["@allegiance info Bravo", "@allegiance hometown"] {
        let (talk, last) = say(&mut inter, &mut game, line);
        assert!(talk.is_empty(), "{line}");
        assert_eq!(
            last.as_deref(),
            Some("This command is unavailable in this world."),
            "{line}"
        );
    }
    assert_eq!(
        say(&mut inter, &mut game, "@help").1.as_deref(),
        Some(pyreal_client_model::cmd::world_commands::SERVER_HELP_1999)
    );
    inter.wire_1999 = false;
    let (talk, _) = say(&mut inter, &mut game, "@g hello all");
    assert!(talk.is_empty(), "the fellowship's channel on a later world");
}

/// The client reads the systems the server announces, not the era's name: a Launch world that
/// announces the Marketplace recall has it, and an end-of-retail world that does not, has not.
#[test]
fn commands_follow_the_announced_systems_not_the_eras_name() {
    use pyreal_primitives::era::{EraFeatures, EraId};
    let run = |features: EraFeatures| {
        let mut game = pyreal_client_model::World::new();
        let mut inter = Interaction::new();
        inter.era_features = features;
        inter.queue(
            vec![],
            vec![UiRequest::ChatLine {
                window: 1,
                text: "@marketplace".into(),
            }],
        );
        inter.run_ui_requests(&mut game, false, ServerTime(1.0));
        inter.take_pending_requests().len()
    };
    let launch_with_marketplace = EraFeatures {
        marketplace_recall: true,
        ..EraId::Launch.features()
    };
    assert_eq!(run(launch_with_marketplace), 1);
    let eor_without_marketplace = EraFeatures {
        marketplace_recall: false,
        ..EraId::Eor.features()
    };
    assert_eq!(run(eor_without_marketplace), 0);
}

#[test]
fn housing_commands_follow_the_announced_feature() {
    for housing in [false, true] {
        let mut game = pyreal_client_model::World::new();
        let mut inter = Interaction::new();
        inter.era_features = pyreal_primitives::era::EraFeatures {
            housing,
            apartments: housing,
            ..pyreal_primitives::era::EraId::Launch.features()
        };
        for command in ["@hr", "@hslist Cottage"] {
            inter.queue(
                vec![],
                vec![UiRequest::ChatLine {
                    window: 1,
                    text: command.into(),
                }],
            );
            inter.run_ui_requests(&mut game, false, ServerTime(1.0));
        }
        let requests = inter.take_pending_requests();
        assert_eq!(requests.len(), if housing { 2 } else { 0 });
        assert_eq!(game.scroll.drain().len(), if housing { 0 } else { 2 });
    }
}

/// On a world whose `@lifestone` is no recall (Launch), `@lifestone` asks whether to kill the
/// character and sends the lifestone event only on a Yes, and `@die` is refused; a world with the
/// recall sends it at once and asks nothing.
#[test]
fn launch_lifestone_asks_to_kill_the_character_and_sends_only_on_yes() {
    use pyreal_client_model::chat_cmd::LIFESTONE_DEATH_CONFIRMATION;
    use pyreal_primitives::era::EraId;
    let line = |inter: &mut Interaction, game: &mut pyreal_client_model::World, text: &str| {
        inter.queue(
            vec![],
            vec![UiRequest::ChatLine {
                window: 1,
                text: text.into(),
            }],
        );
        inter.run_ui_requests(game, false, ServerTime(1.0));
    };
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    inter.era_features = EraId::Launch.features();
    line(&mut inter, &mut game, "@lifestone");
    assert!(
        inter.take_pending_requests().is_empty(),
        "nothing before the answer"
    );
    assert_eq!(
        inter.take_lifestone_death_confirmations(),
        [LIFESTONE_DEATH_CONFIRMATION]
    );
    assert!(inter.take_die_confirmations().is_empty());
    // A No sends nothing: the dialog only calls the Yes.
    assert!(inter.take_pending_requests().is_empty());
    inter.confirm_lifestone_death(&mut game);
    let requests = inter.take_pending_requests();
    assert_eq!(requests.len(), 1);
    assert!(matches!(requests[0], Request::TeleToLifestone(_)));
    // `@die` came later: refused here, with no question.
    line(&mut inter, &mut game, "@die");
    assert!(inter.take_die_confirmations().is_empty());
    assert!(inter.take_pending_requests().is_empty());
    let lines = game.scroll.drain();
    assert_eq!(
        lines.last().map(|l| l.body.as_str()),
        Some("This command is unavailable in this world.")
    );

    // With the recall, `@lifestone` recalls at once and `@die` asks.
    inter.era_features = EraId::Eor.features();
    line(&mut inter, &mut game, "@lifestone");
    assert!(inter.take_lifestone_death_confirmations().is_empty());
    let requests = inter.take_pending_requests();
    assert_eq!(requests.len(), 1);
    assert!(matches!(requests[0], Request::TeleToLifestone(_)));
    line(&mut inter, &mut game, "@die");
    assert_eq!(inter.take_die_confirmations().len(), 1);
}

/// A Launch world lacks `@corpse`, corpse permits, `@log` and the allegiance's later
/// administration: each is refused before it sends anything, and an end-of-retail world takes
/// the same lines as commands.
#[test]
fn launch_refuses_the_later_corpse_log_and_allegiance_commands_locally() {
    use pyreal_primitives::era::EraId;
    let refusal = "This command is unavailable in this world.";
    let commands = [
        "@corpse",
        "@permit add Bravo",
        "@consent who",
        "@allegiance motd",
        "@allegiance boot Bravo",
        "@allegiance officer list",
        "@allegiance ban list",
        "@allegiance name set The Order",
        "@ab Hello",
    ];
    // `@log` is tried only on the Launch world, and names a file in a disposable directory so a
    // broken refusal writes nowhere else.
    let dir =
        std::env::temp_dir().join(format!("pyreal-launch-log-refusal-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("remove this test's old disposable directory");
    }
    std::fs::create_dir_all(&dir).expect("create disposable output directory");
    let log_path = dir.join("chat.txt");
    for era in [EraId::Launch, EraId::Eor] {
        let mut game = pyreal_client_model::World::new();
        let mut inter = Interaction::new();
        inter.era_features = era.features();
        let mut lines: Vec<String> = commands.iter().map(|c| (*c).to_string()).collect();
        if era == EraId::Launch {
            lines.push(format!("@log {}", log_path.display()));
        }
        for text in &lines {
            inter.queue(
                vec![],
                vec![UiRequest::ChatLine {
                    window: 1,
                    text: text.clone(),
                }],
            );
            inter.run_ui_requests(&mut game, false, ServerTime(1.0));
        }
        let refused = game
            .scroll
            .drain()
            .into_iter()
            .filter(|l| l.body == refusal)
            .count();
        if era == EraId::Launch {
            assert_eq!(refused, lines.len(), "every one is refused");
            assert!(inter.take_pending_requests().is_empty());
            assert!(!log_path.exists(), "the refused `@log` opens no file");
        } else {
            assert_eq!(refused, 0);
        }
    }
    std::fs::remove_dir_all(&dir).expect("remove this test's disposable directory");
    // `@allegiance info` is not one of them.
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    inter.era_features = EraId::Launch.features();
    inter.queue(
        vec![],
        vec![UiRequest::ChatLine {
            window: 1,
            text: "@allegiance info Bravo".into(),
        }],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert!(game.scroll.drain().iter().all(|l| l.body != refusal));
}

/// Help on a Launch world says nothing of the commands it lacks, answers `@help` on one as on an
/// unknown command, and tells `@lifestone` as the death it is there.
#[test]
fn help_on_a_launch_world_leaves_out_what_it_lacks_and_tells_lifestone_as_a_death() {
    use pyreal_client_model::cmd::world_commands::LIFESTONE_DEATH_HELP;
    use pyreal_primitives::era::EraId;
    let help = |era: EraId, text: &str| {
        let mut game = pyreal_client_model::World::new();
        let mut inter = Interaction::new();
        inter.era_features = era.features();
        inter.queue(
            vec![],
            vec![UiRequest::ChatLine {
                window: 1,
                text: text.into(),
            }],
        );
        inter.run_ui_requests(&mut game, false, ServerTime(1.0));
        game.scroll
            .drain()
            .into_iter()
            .map(|l| l.body)
            .collect::<String>()
    };
    for name in [
        "die", "pkarena", "corpse", "permit", "consent", "log", "motd",
    ] {
        let said = help(EraId::Launch, &format!("@help {name}"));
        assert_eq!(said, "Unknown command", "{name}");
        assert_ne!(
            help(EraId::Eor, &format!("@help {name}")),
            "Unknown command",
            "{name}"
        );
    }
    let lifestone = help(EraId::Launch, "@help lifestone");
    assert!(
        lifestone.contains(LIFESTONE_DEATH_HELP.trim_end()),
        "{lifestone}"
    );
    assert!(help(EraId::Eor, "@help lifestone").contains("without killing you"));
    let death = help(EraId::Launch, "@help death");
    for gone in [
        "@permit",
        "@consent",
        "@corpse",
        "@die",
        "@pkarena",
        "@marketplace",
    ] {
        assert!(!death.contains(gone), "{gone}: {death}");
    }
    assert!(death.contains("@lifestone"), "{death}");
    let allegiance = help(EraId::Launch, "@help allegiance");
    assert!(allegiance.contains("@allegiance info"), "{allegiance}");
    for gone in [
        "@allegiance boot",
        "@allegiance officer",
        "@allegiance ban",
        "@allegiance name",
        "@allegiance motd",
        "@allegiance broadcast",
    ] {
        assert!(!allegiance.contains(gone), "{gone}: {allegiance}");
    }
    assert!(help(EraId::Eor, "@help allegiance").contains("@allegiance boot"));
}

#[test]
fn the_programs_identity_outlives_the_end_of_a_character_session() {
    let mut interaction = Interaction::new();
    interaction.client_build_id = "pyreal-client 9.8.7";
    interaction.on_end_character_session();
    assert_eq!(interaction.client_build_id, "pyreal-client 9.8.7");
}

#[test]
fn map_teleport_uses_bounded_landscape_cells_and_preserves_destination() {
    let mut world = pyreal_client_model::World::new();
    let mut interaction = Interaction::new();
    for (x, y, expected) in [
        (0, 0, Some(1)),
        (7, 7, Some(0x40)),
        (0xa9, 0xb4, Some(0x1516_000d)),
        (0x7f8, 0, None),
        (0, 0x7f8, None),
        (u32::MAX, 0, None),
        (0, u32::MAX, None),
    ] {
        interaction.queue(vec![], vec![UiRequest::MapTeleport { x, y }]);
        assert!(interaction
            .run_ui_requests(&mut world, false, ServerTime(1.0))
            .is_empty());
        let requests = interaction.take_pending_requests();
        if let Some(cell) = expected {
            let [Request::AdvocateTeleport(request)] = requests.as_slice() else {
                panic!("{requests:?}")
            };
            assert_eq!(request.destination.objcell_id, cell);
            assert_eq!(
                request.destination.frame.origin,
                pyreal_primitives::Vec3::new(10.0, 10.0, 0.0).into()
            );
            assert_eq!(request.destination.frame.orientation.w, 1.0);
            assert!(request.target_name.is_empty());
        } else {
            assert!(requests.is_empty(), "{x}, {y}");
        }
    }
}

#[test]
fn chat_target_sweep_runs_without_a_panel_obeys_the_boundary_and_replaces_nameless_targets() {
    use pyreal_client_contract::chat::mainchat::AutoTargetWorld;
    use pyreal_client_model::chat::TalkFocus;
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let mut facts = AutoTargetWorld {
        player_id: 1,
        selected_id: 2,
        selected_talkable: true,
        selected_name: "First".into(),
        in_range_of_player: vec![2],
        ..Default::default()
    };
    inter.update_chat_target(&mut game, 4.0, &facts);
    assert_eq!(game.chat.last_speakable_target, Some(ObjectId(2)));
    game.chat.set_talk_focus(TalkFocus::Selected);
    facts.in_range_of_player.clear();
    inter.update_chat_target(&mut game, 4.999, &facts);
    assert_eq!(game.chat.last_speakable_target, Some(ObjectId(2)));
    inter.update_chat_target(&mut game, 5.0, &facts);
    assert_eq!(game.chat.last_speakable_target, None);
    assert_eq!(game.chat.talk_focus, TalkFocus::All);
    facts.selected_name.clear();
    facts.in_range_of_player = vec![2, 3];
    inter.update_chat_target(&mut game, 6.0, &facts);
    assert_eq!(game.chat.last_speakable_target, Some(ObjectId(2)));
    assert!(!game.chat.is_talk_focus_enabled(TalkFocus::Selected));
    facts.selected_id = 3;
    facts.selected_name = "Named".into();
    inter.update_chat_target(&mut game, 7.0, &facts);
    assert_eq!(game.chat.last_speakable_target, Some(ObjectId(3)));
    assert!(game.chat.is_talk_focus_enabled(TalkFocus::Selected));
    facts.container_id = 9;
    facts.in_range_of_player = vec![9];
    inter.update_chat_target(&mut game, 8.0, &facts);
    assert_eq!(game.chat.last_speakable_target, Some(ObjectId(3)));
    facts.in_range_of_player.clear();
    facts.owned_by_player = true;
    inter.update_chat_target(&mut game, 9.0, &facts);
    assert_eq!(game.chat.last_speakable_target, Some(ObjectId(3)));
}
#[test]
fn runtime_entry_requests_update_before_following_input_and_submission_records_once_per_window() {
    use pyreal_client_contract::chat::entry::{EntryAction, ReplyTarget};
    let mut game = pyreal_client_model::World::new();
    game.chat.last_teller_name = "Peer".into();
    let mut inter = Interaction::new();
    inter.queue(
        Vec::new(),
        vec![UiRequest::ChatEntry {
            window: 8,
            text: "old".into(),
            action: EntryAction::Reply {
                target: ReplyTarget::LastTeller,
                prefix: "@tell ".into(),
            },
        }],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    let mut update = inter.take_chat_entry_updates().pop().unwrap();
    assert_eq!(update.text, "@tell Peer, ");
    assert!(inter.take_chat_entry_updates().is_empty());
    update.text.push_str("hello");
    inter.queue(
        Vec::new(),
        vec![
            UiRequest::ChatLine {
                window: 8,
                text: update.text.clone(),
            },
            UiRequest::ChatLine {
                window: 8,
                text: String::new(),
            },
            UiRequest::ChatLine {
                window: 1,
                text: "other".into(),
            },
        ],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(2.0));
    assert_eq!(game.chat.entries[&8].history(), [update.text]);
    assert_eq!(game.chat.entries[&1].history(), ["other"]);
    assert!(game.chat.entries[&8].text.is_empty());
    assert_eq!(inter.stats.chat_lines_sent, 2);
}

#[test]
fn typed_tod_is_answered_by_this_client_and_nothing_reaches_the_server() {
    use pyreal_client_model::cmd::tod::{TimeOfDayCommand as Tod, USAGE};
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let typed = [
        (1, "/tod"),
        (1, "@tod 0.5"),
        (8, "/tod dusk"),
        (1, "/TOD reset"),
        (1, "@tod server"),
        (8, "@tod 1.5"),
        (1, "/tod noon please"),
    ];
    inter.queue(
        Vec::new(),
        typed
            .iter()
            .map(|(window, text)| UiRequest::ChatLine {
                window: *window,
                text: (*text).into(),
            })
            .collect(),
    );
    assert!(inter
        .run_ui_requests(&mut game, false, ServerTime(1.0))
        .is_empty());
    assert_eq!(
        inter.take_pending_requests(),
        Vec::<Request>::new(),
        "no line of @tod reaches the server"
    );
    assert_eq!(
        inter.take_time_of_day_commands(),
        vec![
            (Tod::Show, 1),
            (Tod::Set(0.5), 1),
            (Tod::Set(0.75), 8),
            (Tod::Reset, 1),
            (Tod::Reset, 1),
        ],
        "each line that reads is handed on with the window it was typed in"
    );
    assert!(inter.take_time_of_day_commands().is_empty());
    // The two that do not read are refused, one line each, in their own window, and neither is
    // the catch-all "not a valid command".
    let refusals: Vec<_> = game
        .scroll
        .drain()
        .into_iter()
        .map(|line| (line.window, line.chat_type, line.body))
        .collect();
    assert_eq!(refusals.len(), 2, "{refusals:?}");
    for ((window, chat_type, body), (want_window, names)) in
        refusals.iter().zip([(8, "\"1.5\""), (1, "Too many words")])
    {
        assert_eq!(*window, want_window, "{body}");
        assert_eq!(
            *chat_type,
            pyreal_client_model::chat::text_type::LOCAL_ERROR,
            "{body}"
        );
        assert!(body.contains(names), "{body}");
        assert!(body.contains(USAGE), "{body}");
        assert!(
            !body.contains(pyreal_client_model::cmd::NOT_A_VALID_COMMAND),
            "{body}"
        );
    }
    assert_eq!(inter.stats.chat_commands_refused, 2);
}

#[test]
fn typed_weather_is_answered_by_this_client_and_nothing_reaches_the_server() {
    use pyreal_client_model::cmd::weather::{Weather, WeatherCommand as W, USAGE};
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let typed = [
        (1, "/weather"),
        (1, "@weather rain"),
        (8, "/weather SNOW"),
        (1, "/WEATHER clear"),
        (1, "@weather reset"),
        (8, "@weather hail"),
        (1, "/weather rain now"),
    ];
    inter.queue(
        Vec::new(),
        typed
            .iter()
            .map(|(window, text)| UiRequest::ChatLine {
                window: *window,
                text: (*text).into(),
            })
            .collect(),
    );
    assert!(inter
        .run_ui_requests(&mut game, false, ServerTime(1.0))
        .is_empty());
    assert_eq!(
        inter.take_pending_requests(),
        Vec::<Request>::new(),
        "no line of @weather reaches the server"
    );
    assert_eq!(
        inter.take_weather_commands(),
        vec![
            (W::Show, 1),
            (W::Set(Weather::Rain), 1),
            (W::Set(Weather::Snow), 8),
            (W::Set(Weather::Clear), 1),
            (W::Set(Weather::Auto), 1),
        ],
        "each line that reads is handed on with the window it was typed in"
    );
    assert!(inter.take_weather_commands().is_empty());
    // The two that do not read are refused, one line each, in their own window, and neither is
    // the catch-all "not a valid command".
    let refusals: Vec<_> = game
        .scroll
        .drain()
        .into_iter()
        .map(|line| (line.window, line.chat_type, line.body))
        .collect();
    assert_eq!(refusals.len(), 2, "{refusals:?}");
    for ((window, chat_type, body), (want_window, names)) in refusals
        .iter()
        .zip([(8, "\"hail\""), (1, "Too many words")])
    {
        assert_eq!(*window, want_window, "{body}");
        assert_eq!(
            *chat_type,
            pyreal_client_model::chat::text_type::LOCAL_ERROR,
            "{body}"
        );
        assert!(body.contains(names), "{body}");
        assert!(body.contains(USAGE), "{body}");
        assert!(
            !body.contains(pyreal_client_model::cmd::NOT_A_VALID_COMMAND),
            "{body}"
        );
    }
    assert_eq!(inter.stats.chat_commands_refused, 2);
}

#[test]
fn typed_clouds_is_answered_by_this_client_and_nothing_reaches_the_server() {
    use pyreal_client_model::cmd::clouds::{CloudOption as O, CloudsCommand as C, USAGE};
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let typed = [
        (1, "/clouds"),
        (1, "@clouds thick"),
        (8, "/clouds SPEED 0"),
        (1, "/CLOUDS speed reset"),
        (1, "@clouds reset"),
        (8, "@clouds fluffy"),
        (1, "/clouds cover 1 now"),
    ];
    inter.queue(
        Vec::new(),
        typed
            .iter()
            .map(|(window, text)| UiRequest::ChatLine {
                window: *window,
                text: (*text).into(),
            })
            .collect(),
    );
    assert!(inter
        .run_ui_requests(&mut game, false, ServerTime(1.0))
        .is_empty());
    assert_eq!(
        inter.take_pending_requests(),
        Vec::<Request>::new(),
        "no line of @clouds reaches the server"
    );
    assert_eq!(
        inter.take_clouds_commands(),
        vec![
            (C::Show, 1),
            (C::Set(O::Cover, 2.0), 1),
            (C::Set(O::Speed, 0.0), 8),
            (C::Unset(O::Speed), 1),
            (C::Reset, 1),
        ],
        "each line that reads is handed on with the window it was typed in"
    );
    assert!(inter.take_clouds_commands().is_empty());
    // The two that do not read are refused, one line each, in their own window, and neither is
    // the catch-all "not a valid command".
    let refusals: Vec<_> = game
        .scroll
        .drain()
        .into_iter()
        .map(|line| (line.window, line.chat_type, line.body))
        .collect();
    assert_eq!(refusals.len(), 2, "{refusals:?}");
    for ((window, chat_type, body), (want_window, names)) in refusals
        .iter()
        .zip([(8, "\"fluffy\""), (1, "Too many words")])
    {
        assert_eq!(*window, want_window, "{body}");
        assert_eq!(
            *chat_type,
            pyreal_client_model::chat::text_type::LOCAL_ERROR,
            "{body}"
        );
        assert!(body.contains(names), "{body}");
        assert!(body.contains(USAGE), "{body}");
        assert!(
            !body.contains(pyreal_client_model::cmd::NOT_A_VALID_COMMAND),
            "{body}"
        );
    }
    assert_eq!(inter.stats.chat_commands_refused, 2);
}

#[test]
fn typed_moon_is_answered_by_this_client_and_nothing_reaches_the_server() {
    use pyreal_client_model::cmd::moon::{Moon as M, MoonCommand as C, USAGE};
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let typed = [
        (1, "/moon"),
        (1, "@moon new"),
        (8, "/MOON alb 0.5"),
        (1, "/moon rez reset"),
        (1, "@moon reset"),
        (8, "@moon waxing"),
        (1, "/moon rez full now"),
    ];
    inter.queue(
        Vec::new(),
        typed
            .iter()
            .map(|(window, text)| UiRequest::ChatLine {
                window: *window,
                text: (*text).into(),
            })
            .collect(),
    );
    assert!(inter
        .run_ui_requests(&mut game, false, ServerTime(1.0))
        .is_empty());
    assert_eq!(
        inter.take_pending_requests(),
        Vec::<Request>::new(),
        "no line of @moon reaches the server"
    );
    assert_eq!(
        inter.take_moon_commands(),
        vec![
            (C::Show, 1),
            (C::Set(None, 0.0), 1),
            (C::Set(Some(M::Albarel), 0.5), 8),
            (C::Unset(M::Rezarel), 1),
            (C::Reset, 1),
        ],
        "each line that reads is handed on with the window it was typed in"
    );
    assert!(inter.take_moon_commands().is_empty());
    // The two that do not read are refused, one line each, in their own window, and neither is
    // the catch-all "not a valid command".
    let refusals: Vec<_> = game
        .scroll
        .drain()
        .into_iter()
        .map(|line| (line.window, line.chat_type, line.body))
        .collect();
    assert_eq!(refusals.len(), 2, "{refusals:?}");
    for ((window, chat_type, body), (want_window, names)) in refusals
        .iter()
        .zip([(8, "\"waxing\""), (1, "Too many words")])
    {
        assert_eq!(*window, want_window, "{body}");
        assert_eq!(
            *chat_type,
            pyreal_client_model::chat::text_type::LOCAL_ERROR,
            "{body}"
        );
        assert!(body.contains(names), "{body}");
        assert!(body.contains(USAGE), "{body}");
        assert!(
            !body.contains(pyreal_client_model::cmd::NOT_A_VALID_COMMAND),
            "{body}"
        );
    }
    assert_eq!(inter.stats.chat_commands_refused, 2);
}

#[test]
fn typed_report_and_perfcapture_are_answered_by_this_client_and_nothing_reaches_the_server() {
    use pyreal_client_model::cmd::report::{CAPTURE_USAGE, MIN_REPORT_USAGE, REPORT_USAGE};
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let typed = [
        (1, "/report"),
        (8, "@REPORT"),
        (1, "/report now"),
        (8, "/minreport"),
        (1, "@MINREPORT"),
        (8, "/minreport now"),
        (1, "/perfcapture"),
        (8, "@perfcapture 30"),
        (8, "/perfcapture 0"),
        (1, "/perfcapture 5 10"),
    ];
    inter.queue(
        Vec::new(),
        typed
            .iter()
            .map(|(window, text)| UiRequest::ChatLine {
                window: *window,
                text: (*text).into(),
            })
            .collect(),
    );
    assert!(inter
        .run_ui_requests(&mut game, false, ServerTime(1.0))
        .is_empty());
    assert_eq!(
        inter.take_pending_requests(),
        Vec::<Request>::new(),
        "no line of @report or @perfcapture reaches the server"
    );
    assert_eq!(
        inter.take_report_requests(),
        vec![1, 8],
        "each report asked for is handed on with the window it was typed in"
    );
    assert_eq!(inter.take_min_report_requests(), vec![8, 1]);
    assert_eq!(
        inter.take_perf_capture_requests(),
        vec![(10, 1), (30, 8)],
        "each capture that reads is handed on with its seconds and its window"
    );
    assert!(inter.take_report_requests().is_empty());
    assert!(inter.take_min_report_requests().is_empty());
    assert!(inter.take_perf_capture_requests().is_empty());
    // The four that do not read are refused, one line each, in their own window, and none is
    // the catch-all "not a valid command".
    let refusals: Vec<_> = game
        .scroll
        .drain()
        .into_iter()
        .map(|line| (line.window, line.chat_type, line.body))
        .collect();
    assert_eq!(refusals.len(), 4, "{refusals:?}");
    for ((window, chat_type, body), (want_window, usage)) in refusals.iter().zip([
        (1, REPORT_USAGE),
        (8, MIN_REPORT_USAGE),
        (8, CAPTURE_USAGE),
        (1, CAPTURE_USAGE),
    ]) {
        assert_eq!(*window, want_window, "{body}");
        assert_eq!(
            *chat_type,
            pyreal_client_model::chat::text_type::LOCAL_ERROR,
            "{body}"
        );
        assert!(body.contains(usage), "{body}");
        assert!(
            !body.contains(pyreal_client_model::cmd::NOT_A_VALID_COMMAND),
            "{body}"
        );
    }
    assert_eq!(inter.stats.chat_commands_refused, 4);
}

#[test]
fn a_spellbook_filter_change_updates_the_model_view_and_saved_module() {
    use crate::hud::{Hud, HudView};
    use pyreal_client_contract::view::GameView;
    let mut game = pyreal_client_model::World::new();
    let module = pyreal_protocol::login::PlayerModule::default();
    game.player_system.apply_player_module(&module);
    let mut hud = Hud::new();
    hud.player_module = Some(module);
    let mut inter = Interaction::new();
    let mask = 0x1011;
    inter.queue(Vec::new(), vec![UiRequest::SetSpellbookFilter { mask }]);
    assert!(inter
        .run_ui_requests(&mut game, false, ServerTime(1.0))
        .is_empty());
    assert_eq!(game.player_system.spell_filters, mask);
    assert_eq!(
        game.player_system
            .client_packed_module()
            .unwrap()
            .spell_filters,
        mask
    );
    assert_eq!(
        HudView {
            hud: &hud,
            world: &game
        }
        .spell_filters(),
        mask
    );
    assert!(
        matches!(inter.pending_requests(), [Request::SpellbookFilterEvent(m)] if m.filter_mask == mask)
    );
}

#[test]
fn hover_cannot_replace_pending_click_and_hidden_or_absent_answers_complete_with_zero() {
    let mut game = pyreal_client_model::World::new();
    let target = ObjectId(42);
    let mut weenie = pyreal_client_model::weenie::Weenie::new(target);
    weenie.pwd.bitfield = 0x80; // Hidden UI flag; visibility checks use the low byte.
    game.tables.weenies.insert(target, weenie);
    game.selected = Some(ObjectId(99));
    let mut inter = Interaction::new();
    for reason in [
        SearchReason::Select,
        SearchReason::Drop,
        SearchReason::TargetedUse,
    ] {
        inter.reason = reason;
        inter.pick.set_found_object(ObjectId(17), 2);
        inter.dispatch_ui_hover(
            (100, 100),
            Some(target),
            (800, 600),
            &mut game,
            ServerTime(1.0),
        );
        assert_eq!(
            inter.reason, reason,
            "a mouse-move or frame-loop hover must not overwrite pending work"
        );
        assert_eq!(inter.pick.click_object(), (ObjectId(17), 2));
    }
    for answer in [target, ObjectId(123)] {
        inter.reason = SearchReason::Drop;
        inter.drop_item = ObjectId(456); // Absent source: refuse, but still finish the drop tail.
        inter.pick.set_found_object(answer, 3);
        inter.on_world_object_found(answer, &mut game, ServerTime(2.0));
        assert_eq!(inter.pick.click_object(), (ObjectId(0), -1));
        assert_eq!(inter.reason, SearchReason::None);
        assert_eq!(inter.drop_item, ObjectId(0));
        assert_eq!(game.selected, Some(ObjectId(99)));
        assert!(inter.pending_requests().is_empty());
    }
    game.weenie_mut(target).unwrap().pwd.bitfield = 0;
    inter.dispatch_ui_hover(
        (100, 100),
        Some(target),
        (800, 600),
        &mut game,
        ServerTime(3.0),
    );
    assert_eq!(inter.pick.click_object(), (target, -1));
    assert_eq!(
        game.selected,
        Some(ObjectId(99)),
        "positive hover remains non-selecting"
    );
    // It stands as the last found while the next hover's pick is under way.
    inter.note_pointer_over_game_view(true);
    inter.dispatch_ui_hover((110, 100), None, (800, 600), &mut game, ServerTime(4.0));
    assert_eq!(inter.pick.click_object(), (ObjectId(0), -1));
    assert_eq!(inter.last_found(), Some(target));
}

#[test]
fn with_the_right_click_menu_a_right_click_asks_the_menu_for_a_thing_and_examines_a_creature() {
    use pyreal_rules::weenie::item_type;
    let mut game = pyreal_client_model::World::new();
    let (sack, drudge) = (ObjectId(42), ObjectId(43));
    for (id, kind) in [(sack, item_type::CONTAINER), (drudge, item_type::CREATURE)] {
        let mut w = pyreal_client_model::weenie::Weenie::new(id);
        w.pwd.obj_type = kind;
        game.tables.weenies.insert(id, w);
    }
    let examined = |inter: &Interaction| {
        inter
            .pending_requests()
            .iter()
            .any(|r| matches!(r, Request::Appraise(_)))
    };
    let mut inter = Interaction::new();
    inter.right_click_menu = true;
    inter.reason = SearchReason::Examine;
    inter.on_world_object_found(sack, &mut game, ServerTime(1.0));
    assert_eq!(inter.world_menu, Some(sack));
    assert_eq!(
        game.selected,
        Some(sack),
        "the thing is selected for its menu"
    );
    assert!(!examined(&inter));
    inter.world_menu = None;
    inter.reason = SearchReason::Examine;
    inter.on_world_object_found(drudge, &mut game, ServerTime(2.0));
    assert_eq!(inter.world_menu, None);
    assert!(examined(&inter), "a creature is examined");
    // Without the switch, as in the other interfaces, a thing is examined too.
    let mut inter = Interaction::new();
    inter.reason = SearchReason::Examine;
    inter.on_world_object_found(sack, &mut game, ServerTime(3.0));
    assert_eq!(inter.world_menu, None);
    assert!(examined(&inter));
}

/// The pick-up key (Shift+F in the Horizon layout) puts the selection in the backpack, a Sack on
/// the ground as well as a loose thing.
#[test]
fn the_pick_up_key_puts_a_pack_or_a_thing_on_the_ground_in_the_backpack() {
    use pyreal_client_contract::actions::Action;
    use pyreal_protocol::types::PublicWeenieDesc;
    use pyreal_rules::weenie::item_type;
    let (me, sack, gem) = (ObjectId(1), ObjectId(42), ObjectId(43));
    let phys = crate::selection_geometry::SceneSelectionPhysics::default();
    for thing in [sack, gem] {
        let mut game = pyreal_client_model::World::new();
        for (id, pwd) in [
            (
                me,
                PublicWeenieDesc {
                    obj_type: item_type::CREATURE,
                    items_capacity: Some(102),
                    containers_capacity: Some(7),
                    ..PublicWeenieDesc::default()
                },
            ),
            (
                sack,
                PublicWeenieDesc {
                    obj_type: item_type::CONTAINER,
                    items_capacity: Some(24),
                    ..PublicWeenieDesc::default()
                },
            ),
            (gem, PublicWeenieDesc::default()),
        ] {
            let mut w = pyreal_client_model::weenie::Weenie::new(id);
            w.pwd = pwd;
            w.valid = true;
            game.tables.weenies.insert(id, w);
        }
        game.player = Some(me);
        game.view_object_contents(me, &[], &mut pyreal_client_model::RecordingSink::default());
        game.selected = Some(thing);
        let mut inter = Interaction::new();
        inter.on_actions(
            vec![Action::begin(
                pyreal_client_contract::actions::mapped::SELECTION_PICK_UP,
            )],
            &mut game,
            &phys,
            0.0,
            true,
            pyreal_primitives::LocalTime(1.0),
            None,
        );
        assert!(
            inter.pending_requests().iter().any(|r| matches!(
                r,
                Request::PutItemInContainer(m) if m.item == thing && m.container == me
            )),
            "{thing:?}: {:?}",
            inter.pending_requests()
        );
    }
}

/// Oracle: the `SearchReason` ordering and every threshold comparison in the smart-box
/// wrapper's mouse table.
#[test]
fn the_search_reasons_are_ordered_as_the_client_compares_them() {
    assert!(SearchReason::None < SearchReason::MouseOver);
    assert!(SearchReason::MouseOver < SearchReason::Select);
    assert!(SearchReason::Select < SearchReason::Examine);
    assert!(SearchReason::Examine < SearchReason::Use);
    assert!(SearchReason::Use < SearchReason::Drop);
    assert!(SearchReason::Drop < SearchReason::Drag);
    assert!(SearchReason::Drag < SearchReason::TargetedUse);
    assert_eq!(SearchReason::TargetedUse as i32, 7);
}

/// Oracle: the toolbar's message-1 handler maps element ids `0x10000192` through
/// `0x10000195` to combat-mode toggling.
#[test]
fn the_four_stance_icons_are_the_ids_the_toolbar_names() {
    for id in 0x1000_0192..=0x1000_0195u32 {
        assert!(is_combat_mode_button(ElementId(id)), "{id:#X}");
    }
    assert!(!is_combat_mode_button(ElementId(0x1000_0191)));
    assert!(!is_combat_mode_button(ElementId(0x1000_0196)));
}

/// Oracle: `crate::actions::names::ACTION_ENUM_NAMES`, the shipped `ActionMap`'s own enum table.
#[test]
fn the_action_ids_are_the_ones_the_shipped_action_map_names() {
    let name = |a: u32| crate::actions::names::enum_name_for_action(crate::actions::ActionId(a));
    assert_eq!(name(action::COMBAT_TOGGLE_COMBAT.0), "CombatToggleCombat");
    assert_eq!(name(action::COMBAT_LOW_ATTACK.0), "CombatLowAttack");
    assert_eq!(name(action::COMBAT_MEDIUM_ATTACK.0), "CombatMediumAttack");
    assert_eq!(name(action::COMBAT_HIGH_ATTACK.0), "CombatHighAttack");
    assert_eq!(name(action::SELECTION_EXAMINE.0), "SelectionExamine");
    assert_eq!(name(action::USE.0), "USE");
}

/// Oracle: `SplitState`'s contract: `split_size == max_split_size` means *move everything*;
/// there is no separate boolean.
#[test]
fn the_default_split_state_is_a_whole_stack() {
    let i = Interaction::new();
    assert!(
        pyreal_client_model::World::new().split.is_whole_stack(),
        "0 >= 0, so an untouched slider moves the stack"
    );
    assert_eq!(i.search_reason(), SearchReason::None);
    assert_eq!(i.target_mode(), TargetMode::None);
}

#[test]
fn trade_split_notices_replay_in_the_order_the_batch_raised_them() {
    const SOURCE: ObjectId = ObjectId(0x7100_0001);
    const RESULT: ObjectId = ObjectId(0x7100_0002);
    fn game() -> pyreal_client_model::World {
        let mut game = pyreal_client_model::World::new();
        let mut result = pyreal_client_model::Weenie::new(RESULT);
        result.pwd.wcid = 0xCAFE;
        result.pwd.stack_size = Some(3);
        game.tables.weenies.insert(RESULT, result);
        game.trade.pending_split = Some(pyreal_client_model::trade::PendingTradeSplit {
            source: SOURCE,
            wcid: 0xCAFE,
            stack_size: 3,
        });
        game
    }

    let mut matched_first = game();
    let mut out = Notices::default();
    pyreal_client_model::NoticeSink::emit(
        &mut out,
        Notice::ItemAttributesChanged {
            object: RESULT,
            kind: 1,
        },
    );
    pyreal_client_model::NoticeSink::emit(
        &mut out,
        Notice::AttemptFailed {
            object: SOURCE,
            reason: 0,
        },
    );
    let mut inter = Interaction::new();
    inter.absorb(&mut matched_first, out, RecordingRequests::default());
    assert_eq!(inter.take_trade_for_dummies(), vec![RESULT]);

    let mut failed_first = game();
    let mut out = Notices::default();
    pyreal_client_model::NoticeSink::emit(
        &mut out,
        Notice::AttemptFailed {
            object: SOURCE,
            reason: 0,
        },
    );
    pyreal_client_model::NoticeSink::emit(
        &mut out,
        Notice::ItemAttributesChanged {
            object: RESULT,
            kind: 1,
        },
    );
    let mut inter = Interaction::new();
    inter.absorb(&mut failed_first, out, RecordingRequests::default());
    assert!(inter.take_trade_for_dummies().is_empty());
    assert!(failed_first.trade.pending_split.is_none());
}

/// Changing target mode clears a pending leave request, while setting the current mode again
/// preserves it. A generic use can therefore enter targeted-use mode without a stale request
/// canceling that transition during the next use-time update.
#[test]
fn target_mode_change_cancels_pending_leave_but_same_mode_does_not() {
    let mut i = Interaction::new();
    i.set_target_mode(TargetMode::Use);
    i.leave_target_mode = true;
    i.set_target_mode(TargetMode::UseTarget);
    i.run_leave_target_mode();
    assert_eq!(i.target_mode(), TargetMode::UseTarget);
    i.leave_target_mode = true;
    i.set_target_mode(TargetMode::UseTarget);
    i.run_leave_target_mode();
    assert_eq!(i.target_mode(), TargetMode::None);
    assert!(!i.leave_target_mode);
}

/// The make-shortcut key on the selected object: the first empty slot takes it, with the
/// add sent to the server; asked again, the object already has one and the player is told;
/// with every slot full the player is told that instead.
#[test]
fn the_make_shortcut_key_fills_the_first_empty_slot_or_says_why_not() {
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const COAT: ObjectId = ObjectId(0x8000_0010);
    let mut game = pyreal_client_model::World::new();
    game.player = Some(PLAYER);
    game.tables
        .weenies
        .insert(PLAYER, pyreal_client_model::weenie::Weenie::new(PLAYER));
    let mut coat = pyreal_client_model::weenie::Weenie::new(COAT);
    coat.pwd.name = "Academy Coat".to_owned();
    coat.pwd.container_id = Some(PLAYER);
    game.tables.weenies.insert(COAT, coat);
    // Slot 0 is taken by something else, so the first empty slot is 1.
    game.player_system
        .add_shortcut(pyreal_protocol::login::ShortCutData {
            index: 0,
            object_id: PLAYER,
            spell_id: 0,
        });
    let lines = |game: &pyreal_client_model::World| -> Vec<(u32, String)> {
        game.scroll
            .pending()
            .iter()
            .map(|f| (f.chat_type, f.body.clone()))
            .collect()
    };

    let mut inter = Interaction::new();
    inter.queue(Vec::new(), vec![UiRequest::CreateShortcut(COAT)]);
    assert!(inter
        .run_ui_requests(&mut game, false, ServerTime(1.0))
        .is_empty());
    assert_eq!(game.player_system.shortcut_at(1), Some(COAT));
    assert!(
        matches!(
            inter.pending_requests(),
            [Request::AddShortCut(m)] if m.shortcut.index == 1 && m.shortcut.object_id == COAT
        ),
        "{:?}",
        inter.pending_requests()
    );

    let mut inter = Interaction::new();
    inter.queue(Vec::new(), vec![UiRequest::CreateShortcut(COAT)]);
    inter.run_ui_requests(&mut game, false, ServerTime(2.0));
    assert!(
        inter.pending_requests().is_empty(),
        "{:?}",
        inter.pending_requests()
    );
    assert!(
        lines(&game).contains(&(
            0x1A,
            "There is already a shortcut to the Academy Coat".to_owned()
        )),
        "{:?}",
        lines(&game)
    );

    game.player_system.remove_shortcut(1);
    for n in 1..pyreal_client_model::player::SHORTCUT_SLOTS {
        game.player_system
            .add_shortcut(pyreal_protocol::login::ShortCutData {
                index: i32::try_from(n).unwrap(),
                object_id: PLAYER,
                spell_id: 0,
            });
    }
    let mut inter = Interaction::new();
    inter.queue(Vec::new(), vec![UiRequest::CreateShortcut(COAT)]);
    inter.run_ui_requests(&mut game, false, ServerTime(3.0));
    assert!(
        inter.pending_requests().is_empty(),
        "{:?}",
        inter.pending_requests()
    );
    assert!(
        lines(&game).contains(&(0x1A, "There are no free shortcut slots".to_owned())),
        "{:?}",
        lines(&game)
    );
}

/// A thing the client will not make a shortcut to (the shopkeeper's own, or one the pack has no
/// room for), dropped on a used slot of the bar: the shortcut that was there goes to the next empty
/// slot, and the server is told of its new place. With every other slot taken it stays.
///
/// Behaviour: shortcut.bar.a-refused-drop-moves-the-shortcut-that-was-there-to-the-next-free-slot
#[test]
fn a_refused_drop_on_a_used_slot_keeps_the_shortcut_that_was_there() {
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const VENDOR: ObjectId = ObjectId(0x7000_0001);
    const OLD: ObjectId = ObjectId(0x8000_0010);
    const NEW: ObjectId = ObjectId(0x8000_0011);
    const OTHER: ObjectId = ObjectId(0x8000_0100);
    let last = pyreal_client_model::player::SHORTCUT_SLOTS;
    // Whose the thing dropped is, the slots taken, and where the old shortcut goes from slot 3.
    for (owner, taken, to) in [
        (Some(VENDOR), vec![3], 4),
        (Some(VENDOR), vec![3, 4, 5], 6),
        (Some(VENDOR), (3..last).collect(), 0),
        (Some(VENDOR), (0..last).collect(), 3),
        (None, vec![3], 4),
    ] {
        let case = format!("owner {owner:?}, slots taken {taken:?}");
        let mut game = pyreal_client_model::World::new();
        game.player = Some(PLAYER);
        game.shop.vendor_id = Some(VENDOR);
        // A pack with no room.
        let mut player = pyreal_client_model::weenie::Weenie::new(PLAYER);
        player.pwd.items_capacity = Some(0);
        game.tables.weenies.insert(PLAYER, player);
        for (id, container) in [(OLD, Some(PLAYER)), (NEW, owner)] {
            let mut w = pyreal_client_model::weenie::Weenie::new(id);
            w.pwd.container_id = container;
            game.tables.weenies.insert(id, w);
        }
        for n in &taken {
            game.player_system
                .add_shortcut(pyreal_protocol::login::ShortCutData {
                    index: i32::try_from(*n).unwrap(),
                    object_id: if *n == 3 {
                        OLD
                    } else {
                        ObjectId(OTHER.0 + u32::try_from(*n).unwrap())
                    },
                    spell_id: 0,
                });
        }

        let mut inter = Interaction::new();
        let drop = UiRequest::DragDrop {
            item: NEW,
            target: DropTarget::ShortcutSlot(3),
        };
        inter.queue(Vec::new(), vec![drop]);
        inter.run_ui_requests(&mut game, false, ServerTime(1.0));

        assert_eq!(game.player_system.shortcut_slot_of(NEW), None, "{case}");
        assert_eq!(game.player_system.shortcut_slot_of(OLD), Some(to), "{case}");
        assert!(
            matches!(
                inter.pending_requests(),
                [Request::RemoveShortCut(off), Request::AddShortCut(on)]
                    if off.index == 3
                        && on.shortcut.object_id == OLD
                        && usize::try_from(on.shortcut.index) == Ok(to)
            ),
            "{case}: {:?}",
            inter.pending_requests()
        );
    }
}

/// A thing fixed in place, a creature and the shopkeeper's own goods get no shortcut, by the key or
/// by a drop on a slot: the player is told so, and nothing is asked of the server, a pick-up
/// included. A player passes that check, though a creature: the player's own main pack goes on the
/// bar, and for another player it is the pick-up that is refused.
///
/// Behaviour: shortcut.bar.a-thing-fixed-in-place-and-a-creature-get-no-shortcut
#[test]
fn a_thing_fixed_in_place_and_a_creature_get_no_shortcut() {
    use pyreal_rules::weenie::{bitfield, item_type};
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const VENDOR: ObjectId = ObjectId(0x7000_0001);
    const THING: ObjectId = ObjectId(0x8000_0010);
    let creature = item_type::CREATURE;
    // The object, its description bits, its type, whose it is, and whether it may be a shortcut.
    for (what, id, bits, kind, owner, eligible) in [
        ("Door", THING, bitfield::STUCK, 0, None, false),
        ("Drudge", THING, 0, creature, None, false),
        ("Statue", THING, bitfield::STUCK, creature, None, false),
        ("Lamp", THING, 0, 0, Some(VENDOR), false),
        ("Visitor", THING, bitfield::PLAYER, creature, None, true),
        ("Tester", PLAYER, bitfield::PLAYER, creature, None, true),
    ] {
        for by_key in [true, false] {
            let mut game = pyreal_client_model::World::new();
            game.player = Some(PLAYER);
            game.shop.vendor_id = Some(VENDOR);
            game.tables
                .weenies
                .insert(PLAYER, pyreal_client_model::weenie::Weenie::new(PLAYER));
            let mut w = pyreal_client_model::weenie::Weenie::new(id);
            w.pwd.name = what.to_owned();
            w.pwd.bitfield = bits;
            w.pwd.obj_type = kind;
            w.pwd.container_id = owner;
            game.tables.weenies.insert(id, w);

            let mut inter = Interaction::new();
            let ask = if by_key {
                UiRequest::CreateShortcut(id)
            } else {
                UiRequest::DragDrop {
                    item: id,
                    target: DropTarget::ShortcutSlot(3),
                }
            };
            inter.queue(Vec::new(), vec![ask]);
            inter.run_ui_requests(&mut game, false, ServerTime(1.0));

            let case = format!("{what}, by key {by_key}");
            let told: Vec<(u32, String)> = game
                .scroll
                .pending()
                .iter()
                .map(|f| (f.chat_type, f.body.clone()))
                .collect();
            let refusal = (0x1A, format!("You cannot make a shortcut to the {what}"));
            let sent = inter.pending_requests();
            if !eligible {
                assert_eq!(told, [refusal], "{case}");
                assert!(sent.is_empty(), "{case}: {sent:?}");
            } else if id == PLAYER {
                let slot = if by_key { 0 } else { 3 };
                assert!(told.is_empty(), "{case}: {told:?}");
                assert_eq!(game.player_system.shortcut_at(slot), Some(id), "{case}");
            } else {
                assert!(
                    !told.is_empty() && !told.contains(&refusal),
                    "{case}: {told:?}"
                );
                assert!(sent.is_empty(), "{case}: {sent:?}");
            }
        }
    }
}

/// Slots an interface holds for its own buttons are not empty to the make-shortcut key, nor to
/// the shortcut a drop pushes along; with every other slot full there is no free slot.
#[test]
fn the_make_shortcut_key_and_a_pushed_shortcut_pass_over_held_slots() {
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const COAT: ObjectId = ObjectId(0x8000_0010);
    const HAT: ObjectId = ObjectId(0x8000_0011);
    let mut game = pyreal_client_model::World::new();
    game.player = Some(PLAYER);
    game.tables
        .weenies
        .insert(PLAYER, pyreal_client_model::weenie::Weenie::new(PLAYER));
    for (id, name) in [(COAT, "Academy Coat"), (HAT, "Hat")] {
        let mut w = pyreal_client_model::weenie::Weenie::new(id);
        w.pwd.name = name.to_owned();
        w.pwd.container_id = Some(PLAYER);
        game.tables.weenies.insert(id, w);
    }
    let mut inter = Interaction::new();
    inter.held_shortcut_slots = 0b111;
    inter.queue(Vec::new(), vec![UiRequest::CreateShortcut(COAT)]);
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert_eq!(game.player_system.shortcut_at(3), Some(COAT));
    // The hat dropped on the coat's slot pushes the coat right, past held slot 4.
    inter.held_shortcut_slots = 0b1_0111;
    inter.queue(
        Vec::new(),
        vec![UiRequest::DragDrop {
            item: HAT,
            target: pyreal_client_contract::view::DropTarget::ShortcutSlot(3),
        }],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(2.0));
    assert_eq!(game.player_system.shortcut_at(3), Some(HAT));
    assert_eq!(game.player_system.shortcut_at(4), None);
    assert_eq!(game.player_system.shortcut_at(5), Some(COAT));
    // Every slot but the held ones full: none is free.
    game.player_system.remove_shortcut(5);
    let all = pyreal_client_model::player::SHORTCUT_SLOTS;
    inter.held_shortcut_slots = (1 << all) - 1 - (1 << 3);
    inter.queue(Vec::new(), vec![UiRequest::CreateShortcut(COAT)]);
    inter.run_ui_requests(&mut game, false, ServerTime(3.0));
    assert!(!(0..all).any(|n| game.player_system.shortcut_at(n) == Some(COAT)));
}

/// A world with the player and an item in their pack for each of `items`.
fn world_carrying(items: &[ObjectId]) -> pyreal_client_model::World {
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    let mut game = pyreal_client_model::World::new();
    game.player = Some(PLAYER);
    game.tables
        .weenies
        .insert(PLAYER, pyreal_client_model::weenie::Weenie::new(PLAYER));
    for id in items {
        let mut w = pyreal_client_model::weenie::Weenie::new(*id);
        w.pwd.name = format!("Item {:X}", id.0);
        w.pwd.container_id = Some(PLAYER);
        game.tables.weenies.insert(*id, w);
    }
    game
}

/// The slots past the game's eighteen fill, move, swap and empty as the game's do, and nothing is
/// sent for them; the game's own slots are sent as ever.
#[test]
fn shortcuts_past_the_game_s_slots_are_kept_here_and_never_sent() {
    use pyreal_client_contract::view::DropTarget;
    const COAT: ObjectId = ObjectId(0x8000_0010);
    const HAT: ObjectId = ObjectId(0x8000_0011);
    let mut game = world_carrying(&[COAT, HAT]);
    let mut inter = Interaction::new();
    let mut ask = |inter: &mut Interaction, requests: Vec<UiRequest>| {
        inter.queue(Vec::new(), requests);
        inter.run_ui_requests(&mut game, false, ServerTime(1.0));
        [18, 24, 35, 2].map(|n| inter.shortcut_at(n, &game))
    };
    let drop = |item, n| UiRequest::DragDrop {
        item,
        target: DropTarget::ShortcutSlot(n),
    };
    let alias = |item, slot, from| {
        vec![
            UiRequest::RemoveShortcut(item),
            UiRequest::DragDrop {
                item,
                target: DropTarget::ShortcutAlias { slot, from },
            },
        ]
    };
    inter.show_shortcut_slots(36);
    // Filled, and a drop on one that is full pushes what was there to the right.
    let now = ask(&mut inter, vec![drop(COAT, 24)]);
    assert_eq!(now, [None, Some(COAT), None, None]);
    ask(&mut inter, vec![drop(HAT, 24)]);
    // Swapped with one dragged from another slot.
    let now = ask(&mut inter, alias(HAT, 35, 24));
    assert_eq!(now, [None, None, Some(HAT), None]);
    let now = ask(&mut inter, alias(COAT, 35, 25));
    assert_eq!(now, [None, None, Some(COAT), None]);
    // Emptied.
    let now = ask(&mut inter, vec![UiRequest::RemoveShortcut(COAT)]);
    assert_eq!(now, [None; 4]);
    let now = ask(&mut inter, vec![drop(HAT, 18)]);
    assert_eq!(now, [Some(HAT), None, None, None]);
    assert!(
        inter.pending_requests().is_empty(),
        "{:?}",
        inter.pending_requests()
    );
    // One moved into the game's slots leaves its own, and only the add is sent.
    let now = ask(&mut inter, vec![drop(HAT, 2)]);
    assert_eq!(now, [None, None, None, Some(HAT)]);
    assert!(
        matches!(
            inter.pending_requests(),
            [Request::AddShortCut(m)] if m.shortcut.index == 2 && m.shortcut.object_id == HAT
        ),
        "{:?}",
        inter.pending_requests()
    );
}

/// With no longer bar asked for, there is no slot past the eighteenth; with one, the make-shortcut
/// key reaches those past it only once the game's are full.
#[test]
fn the_make_shortcut_key_fills_the_game_s_slots_before_those_past_them() {
    const COAT: ObjectId = ObjectId(0x8000_0010);
    let game_slots = pyreal_client_model::player::SHORTCUT_SLOTS;
    for (shown, want) in [(0, None), (12, None), (24, Some(18))] {
        let mut game = world_carrying(&[COAT]);
        for n in 0..game_slots {
            game.player_system
                .add_shortcut(pyreal_protocol::login::ShortCutData {
                    index: i32::try_from(n).unwrap(),
                    object_id: ObjectId(0x8000_0100 + u32::try_from(n).unwrap()),
                    spell_id: 0,
                });
        }
        let mut inter = Interaction::new();
        inter.show_shortcut_slots(shown);
        inter.queue(Vec::new(), vec![UiRequest::CreateShortcut(COAT)]);
        inter.run_ui_requests(&mut game, false, ServerTime(1.0));
        assert_eq!(inter.shortcut_slot_of(COAT, &game), want, "{shown} shown");
        assert!(inter.pending_requests().is_empty());
        // In a slot no longer shown, it is moved to one that is, and never held twice.
        if want.is_some() {
            inter.show_shortcut_slots(12);
            game.player_system.remove_shortcut(4);
            inter.queue(Vec::new(), vec![UiRequest::CreateShortcut(COAT)]);
            inter.run_ui_requests(&mut game, false, ServerTime(2.0));
            assert_eq!(game.player_system.shortcut_at(4), Some(COAT));
            assert_eq!(inter.shortcut_at(18, &game), None);
        }
    }
}

/// The shortcuts kept on this computer go back where they were, behind the server's own; a 1999
/// server's ninth is its last, so those after it are kept here too. Leaving the world ends them.
#[test]
fn shortcuts_kept_on_this_computer_are_put_back_behind_the_server_s() {
    const COAT: ObjectId = ObjectId(0x8000_0010);
    const HAT: ObjectId = ObjectId(0x8000_0011);
    const RING: ObjectId = ObjectId(0x8000_0012);
    let kept = std::collections::BTreeMap::from([(10, HAT), (20, COAT), (30, RING)]);
    for wire_1999 in [false, true] {
        let mut game = world_carrying(&[COAT, HAT, RING]);
        // The server has the ring in its own slot 3.
        game.player_system
            .add_shortcut(pyreal_protocol::login::ShortCutData {
                index: 3,
                object_id: RING,
                spell_id: 0,
            });
        let mut inter = Interaction::new();
        inter.wire_1999 = wire_1999;
        assert!(!inter.shortcuts_restored());
        inter.restore_shortcuts(&kept, &mut game);
        assert!(inter.shortcuts_restored());
        assert_eq!(inter.shortcut_at(3, &game), Some(RING));
        assert_eq!(inter.shortcut_at(30, &game), None, "held by the server");
        assert_eq!(inter.shortcut_at(20, &game), Some(COAT));
        assert_eq!(inter.shortcut_at(10, &game), wire_1999.then_some(HAT));
        let now = inter.kept_shortcuts(&game);
        let slots: Vec<usize> = now.keys().copied().collect();
        assert_eq!(slots, if wire_1999 { vec![10, 20] } else { vec![20] });
        assert!(inter.pending_requests().is_empty(), "nothing is sent");
        inter.on_end_character_session();
        assert!(!inter.shortcuts_restored());
        assert_eq!(inter.shortcut_at(20, &game), None);
    }
}

/// A drop on somebody the interface names goes to them without a pick, and one they cannot take
/// stays in the pack with a line; neither goes on the ground.
#[test]
fn a_drop_on_a_named_object_is_never_a_drop_on_the_ground() {
    use pyreal_client_contract::view::DropTarget;
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const COAT: ObjectId = ObjectId(0x8000_0010);
    const KEEPER: ObjectId = ObjectId(0x8000_0020);
    const LAMP: ObjectId = ObjectId(0x8000_0021);
    let mut game = pyreal_client_model::World::new();
    game.player = Some(PLAYER);
    for (id, name) in [
        (PLAYER, "Tester"),
        (COAT, "Coat"),
        (KEEPER, "Vault"),
        (LAMP, "Lamp"),
    ] {
        let mut w = pyreal_client_model::weenie::Weenie::new(id);
        w.pwd.name = name.to_owned();
        w.pwd.container_id = (id == COAT).then_some(PLAYER);
        if id == KEEPER {
            w.pwd.obj_type = pyreal_rules::weenie::item_type::CREATURE;
            w.pwd.bitfield = pyreal_rules::weenie::bitfield::VENDOR;
        }
        game.tables.weenies.insert(id, w);
    }
    for onto in [LAMP, KEEPER] {
        let mut inter = Interaction::new();
        inter.player_on_ground = Some(true);
        let target = DropTarget::Object(onto);
        inter.queue(Vec::new(), vec![UiRequest::DragDrop { item: COAT, target }]);
        inter.run_ui_requests(&mut game, false, ServerTime(1.0));
        assert!(!inter.pick.looking_for_object(), "nothing to pick");
        let sent = inter.pending_requests();
        assert!(
            !sent.iter().any(|r| matches!(r, Request::DropItem(_))),
            "{sent:?}"
        );
        assert!(!game.weenie(COAT).expect("held").waiting, "not left greyed");
    }
    assert_eq!(
        game.shop.attempt_sale_object,
        Some(COAT),
        "the shop is asked"
    );
    let said: Vec<String> = game.scroll.drain().into_iter().map(|l| l.body).collect();
    assert!(
        said.iter().any(|l| l.contains("Cannot give Coat to Lamp")),
        "{said:?}"
    );
}

/// Every `PlayerOption_*` row names the option its action spells, no action or option twice.
#[test]
fn the_player_option_actions_name_their_own_options() {
    use pyreal_client_contract::actions::{names::enum_name_for_action, ActionId};
    use pyreal_client_model::player::options::PLAYER_OPTIONS;
    let mut actions = std::collections::BTreeSet::new();
    let mut options = std::collections::BTreeSet::new();
    for (a, o) in PLAYER_OPTION_ACTIONS {
        let want = format!("PlayerOption_{}", PLAYER_OPTIONS[o].0);
        assert_eq!(enum_name_for_action(ActionId(a)), want, "{a:#x}");
        assert!(actions.insert(a) && options.insert(o));
    }
    assert_eq!(player_option_action(0x1000_013F), Some(52));
    assert_eq!(player_option_action(0x1000_0125), Some(46));
    assert_eq!(
        player_option_action(0x1000_012F),
        Some(50),
        "show-cloak flips its option"
    );
}

/// A bound hear-PK-deaths key flips the option both ways, and each flip is saved at once as a
/// `0x0005`; a non-auto-saved option only marks the module dirty.
/// A key bound to an option the world's page leaves out changes nothing and sends nothing; the
/// same key flips it on a world with the system, and the saved value was waiting there.
#[test]
fn an_option_key_does_nothing_where_the_world_leaves_its_row_out() {
    use pyreal_client_contract::actions::{Action, ActionId};
    use pyreal_client_model::player::options::option;
    use pyreal_primitives::era::EraFeatures;
    const DRAG_ITEM_OPENS_TRADE: u32 = 0x1000_0088;
    let mut inter = Interaction::new();
    let mut game = pyreal_client_model::World::new();
    let phys = crate::selection_geometry::SceneSelectionPhysics::default();
    game.player_system
        .options
        .set(option::DRAG_ITEM_ON_PLAYER_OPENS_SECURE_TRADE, true);
    let press = |inter: &mut Interaction, game: &mut pyreal_client_model::World| {
        inter.on_actions(
            vec![Action::begin(ActionId(DRAG_ITEM_OPENS_TRADE))],
            game,
            &phys,
            0.0,
            false,
            pyreal_primitives::LocalTime(1.0),
            None,
        );
        game.player_system
            .options
            .get(option::DRAG_ITEM_ON_PLAYER_OPENS_SECURE_TRADE)
    };
    inter.era_features = EraFeatures {
        trade: false,
        ..EraFeatures::ALL
    };
    assert!(press(&mut inter, &mut game), "the saved value stands");
    assert!(inter.take_pending_requests().is_empty(), "nothing is sent");
    assert_eq!(inter.stats.option_actions_toggled, 0);
    inter.era_features = EraFeatures::ALL;
    assert!(!press(&mut inter, &mut game), "with trade the key flips it");
    assert_eq!(inter.stats.option_actions_toggled, 1);
}

/// `@house recall` on a world with houses and no apartments answers here and sends nothing, as
/// `@hr` does; `@house open` is the houses' and still goes out.
#[test]
fn a_house_recall_is_refused_locally_without_apartments() {
    use pyreal_primitives::era::EraFeatures;
    let run = |features: EraFeatures, line: &str| {
        let mut game = pyreal_client_model::World::new();
        let mut inter = Interaction::new();
        inter.era_features = features;
        inter.queue(
            vec![],
            vec![UiRequest::ChatLine {
                window: 1,
                text: line.into(),
            }],
        );
        inter.run_ui_requests(&mut game, false, ServerTime(1.0));
        inter.take_pending_requests().len()
    };
    let houses_only = EraFeatures {
        apartments: false,
        ..EraFeatures::ALL
    };
    for line in ["@house recall", "@hr", "@hom", "@house mansion_recall"] {
        assert_eq!(run(houses_only, line), 0, "{line}");
        assert_eq!(run(EraFeatures::ALL, line), 1, "{line}");
    }
    assert_eq!(run(houses_only, "@house open"), 1);
}

#[test]
fn a_player_option_action_flips_its_option_and_saves_an_auto_saved_one_at_once() {
    use pyreal_client_contract::actions::{Action, ActionId};
    use pyreal_client_model::player::options::option;
    let mut inter = Interaction::new();
    let mut game = pyreal_client_model::World::new();
    let phys = crate::selection_geometry::SceneSelectionPhysics::default();
    let press = |inter: &mut Interaction, game: &mut pyreal_client_model::World, id| {
        inter.on_actions(
            vec![Action::begin(ActionId(id))],
            game,
            &phys,
            0.0,
            false,
            pyreal_primitives::LocalTime(1.0),
            None,
        )
    };
    let sent = |inter: &mut Interaction| -> Vec<(u32, u32)> {
        inter
            .take_pending_requests()
            .into_iter()
            .filter_map(|r| match r {
                Request::PlayerOptionChanged(e) => Some((e.option, e.value)),
                _ => None,
            })
            .collect()
    };
    assert!(game.player_system.options.hear_pk_deaths());
    assert!(press(&mut inter, &mut game, 0x1000_013F).is_empty());
    assert!(!game.player_system.options.hear_pk_deaths());
    assert_eq!(sent(&mut inter), vec![(52, 0)]);
    assert!(press(&mut inter, &mut game, 0x1000_013F).is_empty());
    assert!(game.player_system.options.hear_pk_deaths());
    assert_eq!(sent(&mut inter), vec![(52, 1)]);

    // Advanced combat UI is not saved at once: it only dirties the module.
    assert!(!game.player_system.options.get(option::ADVANCED_COMBAT_UI));
    assert!(press(&mut inter, &mut game, 0x1000_007D).is_empty());
    assert!(game.player_system.options.get(option::ADVANCED_COMBAT_UI));
    assert!(sent(&mut inter).is_empty());
    assert!(game.player_system.is_dirty());
    assert_eq!(inter.stats.option_actions_toggled, 3);

    // An action with no arm is handed back.
    let left = press(&mut inter, &mut game, 0x1000_0400);
    assert_eq!(left.len(), 1);
}

/// The four item keys of the selection map: Select Self selects the player; Give hands the
/// selected item to the creature selected before it, and refuses out loud when that is no
/// creature; Drop refuses an item the player does not carry; Move to Main Pack asks for the
/// main pack. Each is taken, whatever it then does.
#[test]
fn the_select_self_give_drop_and_main_pack_keys_act_on_the_selection() {
    use pyreal_client_contract::actions::{Action, ActionId};
    use {pyreal_client_model::weenie::Weenie, pyreal_rules::weenie::item_type};
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const COAT: ObjectId = ObjectId(0x8000_0010);
    const GUARD: ObjectId = ObjectId(0x8000_0020);
    const ROCK: ObjectId = ObjectId(0x8000_0030);
    let mut game = pyreal_client_model::World::new();
    game.player = Some(PLAYER);
    game.tables.weenies.insert(PLAYER, Weenie::new(PLAYER));
    let mut coat = Weenie::new(COAT);
    coat.pwd.name = "Academy Coat".to_owned();
    coat.pwd.container_id = Some(PLAYER);
    game.tables.weenies.insert(COAT, coat);
    let mut guard = Weenie::new(GUARD);
    guard.pwd.name = "Town Guard".to_owned();
    guard.pwd.obj_type = item_type::CREATURE;
    game.tables.weenies.insert(GUARD, guard);
    let mut rock = Weenie::new(ROCK);
    rock.pwd.name = "Rock".to_owned();
    game.tables.weenies.insert(ROCK, rock);
    let phys = crate::selection_geometry::SceneSelectionPhysics::default();
    let mut inter = Interaction::new();
    let mut press = |game: &mut pyreal_client_model::World, id: u32| {
        let left = inter.on_actions(
            vec![Action::begin(ActionId(id))],
            game,
            &phys,
            0.0,
            false,
            pyreal_primitives::LocalTime(1.0),
            None,
        );
        assert!(left.is_empty(), "{id:#x} is taken");
        inter.take_pending_requests()
    };
    let said = |game: &pyreal_client_model::World, text: &str| {
        game.scroll
            .pending()
            .iter()
            .any(|f| f.chat_type == 0x1A && f.body.contains(text))
    };

    game.selected = Some(ROCK);
    press(&mut game, action::SELECTION_SELF.0);
    assert_eq!(
        game.selected,
        Some(PLAYER),
        "Select Self selects the player"
    );

    // The main pack: the player has no room in it, and says so.
    game.selected = Some(ROCK);
    assert!(press(&mut game, action::SELECTION_MOVE_TO_MAIN_PACK.0).is_empty());
    assert!(said(&game, "is completely full!"));

    game.selected = Some(COAT);
    game.prev_selected = Some(GUARD);
    let sent = press(&mut game, action::SELECTION_GIVE.0);
    assert!(
        sent.iter().any(
            |r| matches!(r, Request::GiveObjectRequest(g) if g.item == COAT
                && g.target == GUARD)
        ),
        "the coat goes to the guard: {sent:?}"
    );
    assert_eq!(
        game.selected,
        Some(GUARD),
        "and the guard is selected again"
    );

    game.selected = Some(COAT);
    game.prev_selected = Some(ROCK);
    assert!(press(&mut game, action::SELECTION_GIVE.0).is_empty());
    assert!(said(
        &game,
        "You must select a creature or a character to give that to."
    ));

    game.selected = Some(ROCK);
    assert!(press(&mut game, action::SELECTION_DROP.0).is_empty());
    assert!(said(&game, "You must pick that up first"));
}

/// DreamWeave's debuffs and health are read as they come, and never fill the messages kept for its
/// quests. Its health stays out of the health bars extension's.
#[test]
fn dreamweave_s_debuffs_and_health_are_read_apart_from_its_other_messages() {
    use pyreal_client_net::client_session::SessionEvent;
    let event = |op: u32, body: &[u8]| {
        let mut blob = op.to_le_bytes().to_vec();
        blob.extend(body);
        SessionEvent::UiEvent {
            opcode: pyreal_protocol::Opcode(op),
            blob,
        }
    };
    let mut inter = Interaction::new();
    inter.last_use_time = pyreal_primitives::LocalTime(100.0);
    let mut game = pyreal_client_model::World::new();
    // A snapshot: one creature, spell 1234 with 30 seconds left.
    let mut debuffs = vec![1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 7, 0, 0, 0x80, 1, 0];
    debuffs.extend(1234u32.to_le_bytes());
    debuffs.extend(30.0f32.to_le_bytes());
    let mut events = vec![event(0x4457_000D, &[6])];
    events.extend((0..100).map(|_| event(0x4457_0013, &debuffs)));
    // A snapshot: the same creature at 45 percent.
    let hurt = [1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 7, 0, 0, 0x80, 45];
    events.extend((0..100).map(|_| event(0x4457_0019, &hurt)));
    // Its Rynth setting, off, sent without being asked for.
    events.extend((0..100).map(|_| event(0x4457_0017, &[1, 0, 0, 0, 0, 0, 0, 0])));
    crate::dropped::clear();
    apply_events(&mut inter, &events, &mut game);
    assert_eq!(crate::dropped::total(), 0, "none is logged");
    let feed = &game.server_feed;
    assert!(feed.debuffs.sent());
    let on: Vec<_> = feed.debuffs.on(ObjectId(0x8000_0007), 110.0).collect();
    assert_eq!(on, [(1234, Some(20.0))]);
    assert_eq!(feed.healths.named(ObjectId(0x8000_0007)), Some(0.45));
    assert!(!game.healths.sent());
    assert_eq!(game.healths.named(ObjectId(0x8000_0007)), None);
    let kept: Vec<u32> = feed.after(0).map(|m| m.opcode).collect();
    assert_eq!(kept, [0x4457_000D], "the quest message is still there");
}

/// Event `0x0318` queues its one string for a message box, exactly as `0x0004` does.
#[test]
fn event_0318_raises_the_same_pop_up_as_0004() {
    use pyreal_client_net::client_session::SessionEvent;
    fn ui_event<M: pyreal_protocol::Message>(m: &M) -> SessionEvent {
        let mut blob = M::OPCODE.0.to_le_bytes().to_vec();
        blob.extend(pyreal_protocol::write_body(m).expect("a synthetic message encodes"));
        SessionEvent::UiEvent {
            opcode: M::OPCODE,
            blob,
        }
    }
    let mut inter = Interaction::new();
    let mut game = pyreal_client_model::World::new();
    apply_events(
        &mut inter,
        &[
            ui_event(&pyreal_protocol::comms::CommunicationPopUpString0318 {
                message: "Welcome to the Olthoi Horde.".into(),
            }),
            ui_event(&pyreal_protocol::comms::CommunicationPopUpString {
                message: "Welcome back.".into(),
            }),
        ],
        &mut game,
    );
    assert_eq!(
        inter.take_pop_up_strings(),
        vec![
            "Welcome to the Olthoi Horde.".to_owned(),
            "Welcome back.".to_owned()
        ]
    );
    assert_eq!(inter.stats.pop_up_strings, 2);
    assert_eq!(inter.stats.pop_up_strings_undecodable, 0);
}

/// A module as the server sent it, retained, with no generic-qualities bag.
fn module_world() -> pyreal_client_model::World {
    let mut game = pyreal_client_model::World::new();
    game.player_system
        .apply_player_module(&pyreal_protocol::login::PlayerModule::default());
    game
}

/// The module the client would send, put on the wire as `0x01A1` and read back.
fn sent_and_read_back(game: &pyreal_client_model::World) -> pyreal_protocol::login::PlayerModule {
    use pyreal_protocol::login::CharacterCharacterOptionsEvent;
    use pyreal_protocol::Message as _;
    let module = game.player_system.client_packed_module().unwrap();
    let blob = pyreal_protocol::actions::pack_action(1, &CharacterCharacterOptionsEvent { module })
        .unwrap();
    let mut action = pyreal_protocol::actions::unpack_action(&blob).unwrap();
    CharacterCharacterOptionsEvent::read(&mut action.body)
        .unwrap()
        .module
}

#[test]
fn with_no_generic_qualities_from_the_server_the_module_sent_carries_none() {
    use pyreal_protocol::login::player_module_flags as f;
    let mut game = module_world();
    game.player_system
        .set_chat_window_option(1, 0x1000_0086, 120, ServerTime(1.0));
    let packed = game.player_system.client_packed_module().unwrap();
    assert!(packed.generic_qualities.is_none());
    assert_eq!(packed.option_flags & f::GENERIC_QUALITIES_DATA, 0);
    assert!(sent_and_read_back(&game).generic_qualities.is_none());
}

/// `came` with a text of an interface's own under `0xE5`, its place among the entries first.
fn with_an_interface_text(
    mut came: pyreal_protocol::login::PlayerModule,
) -> pyreal_protocol::login::PlayerModule {
    use pyreal_protocol::property::{BaseProperty, BasePropertyValue};
    let text = BaseProperty {
        name: 0xE5,
        value: Some(BasePropertyValue::String("dxhb1;1;".into())),
    };
    came.gameplay_options
        .get_or_insert_with(Default::default)
        .properties
        .entries
        .insert(0, (0xE5, text));
    came
}

#[test]
fn an_interface_s_text_is_removed_from_the_module_alone_and_the_module_sent_once_in_the_world() {
    let came = retail_module();
    let mut game = pyreal_client_model::World::new();
    game.player_system
        .apply_player_module(&with_an_interface_text(came.clone()));
    let mut inter = Interaction::new();
    // A property that is there and is not text, and one that is not there, are left.
    let remove = |property| UiRequest::RemovePlayerModuleString { property };
    inter.queue(Vec::new(), vec![remove(0x1000_0011), remove(0xE6)]);
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert!(!game.player_system.is_dirty());
    inter.queue(Vec::new(), vec![remove(0xE5)]);
    inter.run_ui_requests(&mut game, false, ServerTime(10.0));
    assert_eq!(
        sent_and_read_back(&game).gameplay_options,
        came.gameplay_options
    );
    let sent = |inter: &Interaction| inter.stats.player_modules_sent;
    inter.run_player_module_use_time(&mut game, ServerTime(30.0));
    assert_eq!(
        sent(&inter),
        0,
        "never before the character is in the world"
    );
    game.player_system.login_complete_sent = true;
    inter.run_player_module_use_time(&mut game, ServerTime(31.0));
    inter.run_player_module_use_time(&mut game, ServerTime(60.0));
    assert_eq!(sent(&inter), 1, "one save");
    assert!(matches!(
        inter.pending_requests(),
        [Request::CharacterOptionsEvent(_)]
    ));
}

/// ACE keeps the gameplay options it has where a module carries none, so emptied ones are sent.
#[test]
fn gameplay_options_a_removal_empties_are_sent_empty_and_not_after_the_next_login() {
    use pyreal_protocol::login::player_module_flags as f;
    let mut game = pyreal_client_model::World::new();
    game.player_system
        .apply_player_module(&with_an_interface_text(Default::default()));
    assert!(game
        .player_system
        .remove_gameplay_option_string(0xE5, ServerTime(1.0)));
    let back = sent_and_read_back(&game);
    assert_ne!(back.option_flags & f::GAMEPLAY_OPTIONS, 0);
    assert!(back
        .gameplay_options
        .as_ref()
        .unwrap()
        .properties
        .entries
        .is_empty());
    game.player_system.apply_player_module(&back);
    assert_eq!(
        sent_and_read_back(&game).option_flags & f::GAMEPLAY_OPTIONS,
        0
    );
}

#[test]
fn a_line_sent_on_the_players_behalf_is_never_an_extensions_command_and_stays_out_of_the_history() {
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    inter.set_extension_verbs(vec!["go".to_owned(), "plugin".to_owned()]);
    inter.queue(
        Vec::new(),
        vec![
            UiRequest::ChatLineOnBehalf {
                window: 1,
                text: "/go now".into(),
            },
            UiRequest::ChatLineOnBehalf {
                window: 1,
                text: "\u{FF0F}plugin unload network.dereth.tank".into(),
            },
        ],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert!(
        inter.take_extension_commands().is_empty(),
        "neither line is taken for a command"
    );
    assert!(
        game.chat
            .entries
            .get(&1)
            .is_none_or(|e| e.history().is_empty()),
        "nor kept in the history"
    );
    inter.queue(
        Vec::new(),
        vec![UiRequest::ChatLine {
            window: 1,
            text: "/go now".into(),
        }],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(2.0));
    let typed = inter.take_extension_commands();
    assert_eq!(
        typed
            .iter()
            .map(|c| (c.verb.as_str(), c.args.as_str()))
            .collect::<Vec<_>>(),
        [("go", "now")],
        "the same line typed is the command"
    );
    assert_eq!(game.chat.entries[&1].history(), ["/go now"]);
}

#[test]
fn a_line_sent_on_the_players_behalf_never_opens_a_file_it_names() {
    let dir = std::env::temp_dir().join(format!("pyreal-behalf-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("script.txt");
    std::fs::write(&script, "@say read from the file\n").unwrap();
    let marker = dir.join("marker.txt");
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let lines = [
        format!("/loadfile {}", script.display()),
        format!("  @LOADFILE, {}", script.display()),
        format!("\u{FF0F}loadfile {}", script.display()),
        format!("/log {}", marker.display()),
        format!("/saveui {}", marker.display()),
        format!("/loadui {}", script.display()),
    ];
    for text in lines.clone() {
        inter.queue(
            Vec::new(),
            vec![UiRequest::ChatLineOnBehalf { text, window: 0 }],
        );
        inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    }
    let said: Vec<String> = game.scroll.drain().into_iter().map(|l| l.body).collect();
    assert_eq!(said.len(), lines.len(), "one refusal each: {said:?}");
    assert!(
        said.iter().all(|l| l.contains("must be entered manually")),
        "{said:?}"
    );
    assert!(inter.take_pending_requests().is_empty(), "nothing said");
    assert!(!marker.exists(), "no file made");
    // The same line typed is the player's, and reads the file.
    inter.queue(
        Vec::new(),
        vec![UiRequest::ChatLine {
            window: 0,
            text: lines[0].clone(),
        }],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(2.0));
    assert!(
        game.scroll
            .drain()
            .iter()
            .any(|l| l.body.contains("read from the file")),
        "a typed line still reads its file"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// On Hollowtide a plugin's lines wait for room, and what the player types or clicks never does.
#[test]
fn on_a_server_with_a_chat_limit_automation_waits_and_the_player_does_not() {
    let said = |inter: &mut Interaction| -> Vec<String> {
        let sent = inter.take_pending_requests();
        sent.into_iter()
            .filter_map(|r| match r {
                Request::Talk(t) => Some(t.message),
                _ => None,
            })
            .collect()
    };
    let behalf = |n: usize| UiRequest::ChatLineOnBehalf {
        window: 0,
        text: format!("@auto {n}"),
    };
    let mut game = pyreal_client_model::World::new();
    // Anywhere else all of them go at once.
    let mut inter = Interaction::new();
    inter.queue_on_behalf((0..8).map(behalf).collect());
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert_eq!(said(&mut inter).len(), 8);

    let mut inter = Interaction::new();
    inter
        .chat_pace
        .follow(crate::known_servers::facts(Some("hollowtide")).chat);
    inter.queue_on_behalf((0..5).map(behalf).collect());
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert_eq!(said(&mut inter), ["@auto 0", "@auto 1", "@auto 2"]);
    // Ten typed lines, and one the interface sends for a click, all go in the same frame.
    let mut lines: Vec<_> = (0..10)
        .map(|n| UiRequest::ChatLine {
            window: 0,
            text: format!("@typed {n}"),
        })
        .collect();
    lines.push(UiRequest::ChatLineOnBehalf {
        window: 0,
        text: "@clicked".into(),
    });
    inter.queue(Vec::new(), lines);
    inter.run_ui_requests(&mut game, false, ServerTime(2.0));
    assert_eq!(said(&mut inter).len(), 11);
    // The quest list is the server's own query, which it counts apart.
    let log = UiRequest::ChatLineOnBehalf {
        window: 0,
        text: "@questlog".into(),
    };
    inter.queue_on_behalf(vec![log]);
    inter.run_ui_requests(&mut game, false, ServerTime(3.0));
    assert_eq!(said(&mut inter), ["@questlog"]);
    inter.run_ui_requests(&mut game, false, ServerTime(12.5));
    assert!(said(&mut inter).is_empty(), "the typed ones still count");
    inter.run_ui_requests(&mut game, false, ServerTime(13.5));
    assert_eq!(said(&mut inter), ["@auto 3", "@auto 4"], "nothing is lost");
}

#[test]
fn a_typed_line_no_hook_claims_is_handed_to_the_hook_as_sent_and_a_line_on_behalf_is_not() {
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    inter.set_extension_verbs(vec!["go".to_owned()]);
    inter.queue(
        Vec::new(),
        vec![
            UiRequest::ChatLine {
                window: 1,
                text: "/myquests".into(),
            },
            UiRequest::ChatLine {
                window: 1,
                text: "/go now".into(),
            },
            UiRequest::ChatLineOnBehalf {
                window: 1,
                text: "/myquests".into(),
            },
        ],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert_eq!(inter.take_player_sent(), ["/myquests"]);
    assert_eq!(inter.take_extension_commands().len(), 1, "the claimed line");
    assert!(inter.take_player_sent().is_empty(), "taken once");
}

#[test]
fn a_typed_line_waits_for_a_hook_that_asks_and_then_goes_on_as_typed() {
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let line = |text: &str| UiRequest::ChatLine {
        window: 1,
        text: text.into(),
    };
    inter.set_extension_verbs(vec!["plugin".to_owned()]);
    inter.set_hold_typed(true);
    let behalf = UiRequest::ChatLineOnBehalf {
        window: 1,
        text: "/myquests".into(),
    };
    let lines = vec![line("/plugin list"), line("/myquests"), behalf];
    inter.queue(Vec::new(), lines);
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert_eq!(inter.take_extension_commands().len(), 1, "never waits");
    assert_eq!(inter.take_pending_requests().len(), 1, "the one on behalf");
    let held = inter.take_held_typed();
    assert_eq!(held.len(), 1);
    assert!(inter.take_player_sent().is_empty());
    inter.release_typed(held);
    inter.run_ui_requests(&mut game, false, ServerTime(2.0));
    assert!(inter.take_held_typed().is_empty(), "it waits once");
    assert_eq!(inter.take_player_sent(), ["/myquests"]);
    assert_eq!(inter.take_pending_requests().len(), 1);
    let history = game.chat.entries[&1].history();
    assert_eq!(history, ["/plugin list", "/myquests"], "kept once");
}

#[test]
fn endurance_help_never_advertises_later_benefits_on_launch() {
    use pyreal_primitives::EraId;
    for era in EraId::ALL {
        let mut game = pyreal_client_model::World::new();
        let mut inter = Interaction::new();
        inter.era_features = era.features();
        inter.queue(
            vec![],
            vec![UiRequest::ChatLine {
                window: 8,
                text: "@endurance".into(),
            }],
        );
        inter.run_ui_requests(&mut game, false, ServerTime(1.0));
        assert!(inter.take_pending_requests().is_empty());
        let lines = game.scroll.drain();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].window, 8);
        if era == EraId::Launch {
            assert_eq!(lines[0].body, "This command is unavailable in this world.");
            assert_eq!(inter.stats.chat_commands_refused, 1);
        } else {
            assert!(lines[0].body.contains("stamina"));
            assert_eq!(inter.stats.chat_commands_refused, 0);
        }
    }
}

/// A file that loads itself stops at the nesting cap with one line, rather than overflowing.
#[test]
fn a_loadfile_that_loads_itself_stops_at_the_nesting_cap() {
    let dir = std::env::temp_dir().join(format!("pyreal-loadfile-loop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create disposable directory");
    let path = dir.join("a.txt");
    std::fs::write(&path, format!("@loadfile {}\n", path.display())).expect("write the file");
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    inter.queue(
        vec![],
        vec![UiRequest::ChatLine {
            window: 1,
            text: format!("@loadfile {}", path.display()),
        }],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    let lines = game.scroll.drain();
    let capped = lines
        .iter()
        .filter(|l| l.body == super::chat::LOADFILE_TOO_DEEP)
        .count();
    assert_eq!(capped, 1);
    std::fs::remove_dir_all(&dir).expect("remove this test's disposable directory");
}

#[test]
fn percent_t_in_a_typed_line_names_the_selection_and_history_keeps_it_as_typed() {
    const ROCK: ObjectId = ObjectId(0x8000_0042);
    let mut game = pyreal_client_model::World::new();
    let mut rock = pyreal_client_model::weenie::Weenie::new(ROCK);
    rock.pwd.name = "Rock".to_owned();
    game.tables.weenies.insert(ROCK, rock);
    game.selected = Some(ROCK);
    let mut inter = Interaction::new();
    inter.queue(
        Vec::new(),
        vec![UiRequest::ChatLine {
            window: 1,
            text: "@tell Alba, look at <t> and %T".into(),
        }],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    let sent = format!("{:?}", inter.take_pending_requests());
    assert!(sent.contains("look at Rock and Rock"), "{sent}");
    assert_eq!(
        game.chat.entries[&1].history(),
        ["@tell Alba, look at <t> and %T"]
    );
    assert_eq!(game.chat.recent_tells, ["Alba"]);
}

/// Dereth's extensions are the connection's: entering the world, which ends the last character's
/// session, keeps them.
#[test]
fn the_world_s_extensions_outlive_a_character_session() {
    let mut interaction = Interaction::new();
    interaction.set_extensions(vec![pyreal_protocol::extensions::AI_FELLOWS.to_owned()]);
    interaction.on_end_character_session();
    assert!(interaction.has_extension(pyreal_protocol::extensions::AI_FELLOWS));
}

/// A world with the health bars extension is told once in the world when the bars are off, again
/// when they change, and anew on another connection; any other world never.
#[test]
fn a_world_sending_every_health_is_told_when_the_bars_are_off() {
    use pyreal_protocol::extensions::{HealthWatch, HEALTH_BARS};
    let watches = |inter: &mut Interaction| -> Vec<u32> {
        inter
            .take_pending_requests()
            .into_iter()
            .filter_map(|r| match r {
                pyreal_client_model::Request::HealthWatch(HealthWatch { on }) => Some(on),
                _ => None,
            })
            .collect()
    };
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let frame = |inter: &mut Interaction, game: &mut pyreal_client_model::World, r| {
        inter.queue(Vec::new(), r);
        inter.run_ui_requests(game, false, ServerTime(1.0));
    };
    // Bars on: nothing to say, the world sends them anyway.
    inter.set_extensions(vec![HEALTH_BARS.to_owned()]);
    game.player = Some(ObjectId(0x5000_0001));
    frame(&mut inter, &mut game, vec![UiRequest::HealthBars(true)]);
    assert!(watches(&mut inter).is_empty());
    // Off: said once, and not again while it stays off, past a character's session too.
    frame(&mut inter, &mut game, vec![UiRequest::HealthBars(false)]);
    frame(&mut inter, &mut game, Vec::new());
    assert_eq!(watches(&mut inter), [0]);
    inter.on_end_character_session();
    frame(&mut inter, &mut game, Vec::new());
    assert!(watches(&mut inter).is_empty());
    frame(&mut inter, &mut game, vec![UiRequest::HealthBars(true)]);
    assert_eq!(watches(&mut inter), [1]);
    // A new connection's world has them on again; off, it is told once the player is in it.
    frame(&mut inter, &mut game, vec![UiRequest::HealthBars(false)]);
    inter.set_extensions(vec![HEALTH_BARS.to_owned()]);
    game.player = None;
    frame(&mut inter, &mut game, Vec::new());
    assert_eq!(watches(&mut inter), [0], "the old connection's");
    game.player = Some(ObjectId(0x5000_0001));
    frame(&mut inter, &mut game, Vec::new());
    assert_eq!(watches(&mut inter), [0]);
    // A world without the extension is never told.
    inter.set_extensions(Vec::new());
    frame(&mut inter, &mut game, vec![UiRequest::HealthBars(true)]);
    frame(&mut inter, &mut game, vec![UiRequest::HealthBars(false)]);
    assert!(watches(&mut inter).is_empty());
}

/// A world object picked to select is lit bright at once, then dim, bright, dim and restored a
/// fifth of a second apart, and each frame's drain leaves the queue empty.
#[test]
fn a_selected_world_object_blinks_twice_and_its_lighting_queue_drains() {
    use pyreal_animation::parts::LightingMode::{High, Low, Restore};
    let mut game = pyreal_client_model::World::new();
    let target = ObjectId(42);
    game.tables
        .weenies
        .insert(target, pyreal_client_model::weenie::Weenie::new(target));
    let mut inter = Interaction::new();
    inter.reason = SearchReason::Select;
    inter.pick.set_found_object(target, 0);
    inter.on_world_object_found(target, &mut game, ServerTime(1.0));
    assert_eq!(inter.take_pending_lighting(), [(target, High)]);
    let mut seen = Vec::new();
    for frame in 1..=60 {
        let now = 1.0 + f64::from(frame) / 30.0;
        inter.global_loop_lighting(now);
        seen.extend(inter.take_pending_lighting());
        assert!(inter.take_pending_lighting().is_empty());
    }
    assert_eq!(
        seen,
        [
            (target, Low),
            (target, High),
            (target, Low),
            (target, Restore)
        ]
    );
    assert_eq!(inter.selection_flip_count(), 0);
}

#[test]
fn typed_wp_and_way_are_answered_by_this_client_and_nothing_reaches_the_server() {
    use pyreal_client_model::cmd::waypoint::{Spot, WaypointCommand as W, USAGE, WP_USAGE};
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let typed = [
        (1, "/wp"),
        (8, "@wp"),
        (1, "@WP here Mosswart camp"),
        (1, "/wp target"),
        (8, "/wp selected The chief"),
        (1, "/wp 12.3N, 45.6E Camp"),
        (1, "@wp show"),
        (1, "/wp clear"),
        (1, "/way"),
        (1, "/way here"),
        (8, "/wp Holtburg"),
        (1, "/way 120N 3E"),
    ];
    inter.queue(
        Vec::new(),
        typed
            .iter()
            .map(|(window, text)| UiRequest::ChatLine {
                window: *window,
                text: (*text).into(),
            })
            .collect(),
    );
    assert!(inter
        .run_ui_requests(&mut game, false, ServerTime(1.0))
        .is_empty());
    assert_eq!(
        inter.take_pending_requests(),
        Vec::<Request>::new(),
        "no line of @wp or @way reaches the server"
    );
    assert_eq!(
        inter.take_waypoint_spots(),
        vec![
            (Spot::Here, None, 1),
            (Spot::Here, None, 8),
            (Spot::Here, Some("Mosswart camp".to_owned()), 1),
            (Spot::Target, None, 1),
            (Spot::Target, Some("The chief".to_owned()), 8),
            (Spot::Here, None, 1),
        ],
        "here and target go to App with their names and windows"
    );
    assert_eq!(
        inter.take_waypoint_commands(),
        vec![
            (
                W::Set {
                    ns: 12.3,
                    ew: 45.6,
                    name: Some("Camp".to_owned()),
                },
                1
            ),
            (W::Show, 1),
            (W::Clear, 1),
            (W::Show, 1),
        ],
        "the rest go to the interface as they are"
    );
    let refusals: Vec<_> = game
        .scroll
        .drain()
        .into_iter()
        .map(|line| (line.window, line.chat_type, line.body))
        .collect();
    assert_eq!(
        refusals,
        vec![
            (
                8,
                pyreal_client_model::chat::text_type::LOCAL_ERROR,
                format!("\"Holtburg\" is not a place. {WP_USAGE}")
            ),
            (
                1,
                pyreal_client_model::chat::text_type::LOCAL_ERROR,
                format!("120.0N 3.0E is off the map. {USAGE}")
            ),
        ]
    );
    assert_eq!(inter.stats.chat_commands_refused, 2);
}

#[test]
fn typed_sense_is_answered_by_this_client_and_nothing_reaches_the_server() {
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let typed = [
        (1, "/sense Olthoi Queen"),
        (8, "@SENSE   drudge "),
        (1, "/sense"),
    ];
    inter.queue(
        Vec::new(),
        typed
            .iter()
            .map(|(window, text)| UiRequest::ChatLine {
                window: *window,
                text: (*text).into(),
            })
            .collect(),
    );
    assert!(inter
        .run_ui_requests(&mut game, false, ServerTime(1.0))
        .is_empty());
    assert_eq!(
        inter.take_pending_requests(),
        Vec::<Request>::new(),
        "no line of @sense reaches the server"
    );
    assert_eq!(
        inter.take_sense_commands(),
        [
            ("Olthoi Queen".to_owned(), 1),
            ("drudge".to_owned(), 8),
            (String::new(), 1),
        ]
    );
    assert!(inter.take_sense_commands().is_empty());
    assert!(game.scroll.drain().is_empty(), "the interface answers");
}

/// The server's walk to something the client asked to use (the player's or automation's request)
/// is the walk a frame hook waits for; its chase of a monster attacked is not, nor anything about
/// the player's own things.
#[test]
fn only_a_use_of_something_in_the_world_is_a_walk_a_hook_waits_for() {
    use pyreal_client_model::weenie::{item_useable, Weenie};
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const VENDOR: ObjectId = ObjectId(0x7A9B_4081);
    const CORPSE: ObjectId = ObjectId(0x7A9B_4082);
    const MONSTER: ObjectId = ObjectId(0x7A9B_4083);
    const POTION: ObjectId = ObjectId(0x8000_0010);
    // The world as each use finds it: the client makes one use at a time.
    let world = || {
        let mut game = pyreal_client_model::World::new();
        game.player = Some(PLAYER);
        game.tables.weenies.insert(PLAYER, Weenie::new(PLAYER));
        for (id, name) in [(VENDOR, "Vendor"), (CORPSE, "Corpse"), (MONSTER, "Monster")] {
            let mut w = Weenie::new(id);
            w.pwd.name = name.to_owned();
            w.pwd.bitfield = pyreal_rules::weenie::bitfield::STUCK;
            w.pwd.useability = Some(item_useable::REMOTE);
            game.tables.weenies.insert(id, w);
        }
        let mut potion = Weenie::new(POTION);
        potion.pwd.container_id = Some(PLAYER);
        potion.pwd.useability = Some(item_useable::CONTAINED);
        game.tables.weenies.insert(POTION, potion);
        game
    };
    let game = world();
    let mut inter = Interaction::new();
    // Automation swings at a monster out of reach: the server chases it.
    inter.outbox.push(Request::TargetedMeleeAttack(
        pyreal_protocol::combat::CombatTargetedMeleeAttack {
            target: MONSTER,
            attack_height: 2,
            power_level: 1.0,
        },
    ));
    frame::flush_requests(&mut inter, &game, None, true);
    assert!(!inter.asked_to_approach([MONSTER, MONSTER]), "the chase");
    let used = |id: ObjectId, behalf: bool| {
        let game = &mut world();
        let mut inter = Interaction::new();
        inter.note_arrival_pending(false);
        if behalf {
            inter.queue_on_behalf(vec![UiRequest::Use(id)]);
        } else {
            inter.queue(vec![], vec![UiRequest::Use(id)]);
        }
        inter.run_ui_requests(game, true, ServerTime(1.0));
        frame::flush_requests(&mut inter, game, None, true);
        inter
    };
    assert!(
        used(VENDOR, false).asked_to_approach([VENDOR, VENDOR]),
        "the player's use of a vendor"
    );
    assert!(
        used(CORPSE, true).asked_to_approach([CORPSE, CORPSE]),
        "automation's use of a corpse"
    );
    assert!(
        !used(POTION, false).asked_to_approach([POTION, POTION]),
        "the player's own potion"
    );
    assert!(
        !inter.asked_to_approach([ObjectId(0), ObjectId(0)]),
        "a walk to a place"
    );
}

/// A use of something in the world made before the client has told the server it has arrived
/// from a teleport waits, and goes out once the arrival is reported, in the order it was made;
/// a use of the player's own things goes out at once; a character session that ends first sends
/// none of what it held.
#[test]
fn a_use_of_the_world_made_before_the_arrival_waits_for_it_and_the_players_own_do_not() {
    use pyreal_client_model::weenie::{item_useable, Weenie};
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const PORTAL: ObjectId = ObjectId(0x7A9B_4080);
    const POTION: ObjectId = ObjectId(0x8000_0010);
    let mut game = pyreal_client_model::World::new();
    game.player = Some(PLAYER);
    game.tables.weenies.insert(PLAYER, Weenie::new(PLAYER));
    let mut portal = Weenie::new(PORTAL);
    portal.pwd.name = "Portal to Town Network".to_owned();
    portal.pwd.bitfield = pyreal_rules::weenie::bitfield::STUCK;
    portal.pwd.useability = Some(item_useable::REMOTE);
    game.tables.weenies.insert(PORTAL, portal);
    let mut potion = Weenie::new(POTION);
    potion.pwd.name = "Health Potion".to_owned();
    potion.pwd.container_id = Some(PLAYER);
    potion.pwd.useability = Some(item_useable::CONTAINED);
    game.tables.weenies.insert(POTION, potion);
    let uses = |sent: &[Request]| -> Vec<ObjectId> {
        sent.iter()
            .filter_map(|r| match r {
                Request::UseEvent(m) => Some(m.object),
                _ => None,
            })
            .collect()
    };
    let mut inter = Interaction::new();
    let frame = |inter: &mut Interaction,
                 game: &mut pyreal_client_model::World,
                 now: f64,
                 used: Option<ObjectId>| {
        if let Some(id) = used {
            inter.queue(vec![], vec![UiRequest::Use(id)]);
            assert!(inter
                .run_ui_requests(game, true, ServerTime(now))
                .is_empty());
        }
        frame::flush_requests(inter, game, None, true);
        uses(&inter.last_sent)
    };

    // In portal space: the portal waits, the potion does not.
    inter.note_arrival_pending(true);
    assert_eq!(frame(&mut inter, &mut game, 10.0, Some(PORTAL)), vec![]);
    assert_eq!(
        frame(&mut inter, &mut game, 10.5, Some(POTION)),
        vec![POTION]
    );
    assert_eq!(frame(&mut inter, &mut game, 11.0, None), vec![]);
    assert_eq!(inter.held_uses(), 1);

    // The arrival is reported: the portal's use goes out, once.
    inter.note_arrival_pending(false);
    assert_eq!(frame(&mut inter, &mut game, 12.0, None), vec![PORTAL]);
    assert_eq!(frame(&mut inter, &mut game, 12.5, None), vec![]);
    assert_eq!(inter.held_uses(), 0);

    // Held, and then the character leaves the world before arriving: nothing goes out.
    inter.note_arrival_pending(true);
    assert_eq!(frame(&mut inter, &mut game, 13.0, Some(PORTAL)), vec![]);
    game.player = None;
    inter.note_arrival_pending(false);
    assert_eq!(frame(&mut inter, &mut game, 14.0, None), vec![]);
    assert_eq!(inter.held_uses(), 0);
}

/// A plugin's or automation's selection is marked as not the player's; the player's own selection,
/// even of the same object, clears the mark.
#[test]
fn a_selection_made_on_the_player_s_behalf_is_marked_as_automatic() {
    let (bat, rat) = (ObjectId(0x5000_0001), ObjectId(0x5000_0002));
    let mut game = pyreal_client_model::World::new();
    for id in [bat, rat] {
        game.tables
            .weenies
            .insert(id, pyreal_client_model::Weenie::new(id));
    }
    let mut inter = Interaction::new();
    inter.queue(vec![], vec![UiRequest::Select(bat)]);
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert!(!game.selection_automatic);
    inter.queue_on_behalf(vec![UiRequest::Select(bat)]);
    inter.run_ui_requests(&mut game, false, ServerTime(2.0));
    assert!(
        !game.selection_automatic,
        "a plugin selecting what the player had stays the player's"
    );
    inter.queue_on_behalf(vec![UiRequest::Select(rat)]);
    inter.run_ui_requests(&mut game, false, ServerTime(3.0));
    assert_eq!(game.selected, Some(rat));
    assert!(game.selection_automatic);
    inter.queue(vec![], vec![UiRequest::Select(rat)]);
    inter.run_ui_requests(&mut game, false, ServerTime(4.0));
    assert!(!game.selection_automatic, "the player picked it again");
}

/// A use on the player's behalf (Auto-Loot opening a corpse) is marked, and the player's own use
/// clears the mark.
#[test]
fn a_use_on_the_player_s_behalf_is_marked_until_the_player_uses_something() {
    let (corpse, chest) = (ObjectId(0x8000_0001), ObjectId(0x7000_0001));
    let mut game = pyreal_client_model::World::new();
    for id in [corpse, chest] {
        game.tables
            .weenies
            .insert(id, pyreal_client_model::Weenie::new(id));
    }
    let mut inter = Interaction::new();
    inter.queue_on_behalf(vec![UiRequest::Use(corpse)]);
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert_eq!(game.used_on_behalf, Some(corpse));
    inter.queue(vec![], vec![UiRequest::Use(chest)]);
    inter.run_ui_requests(&mut game, false, ServerTime(2.0));
    assert_eq!(game.used_on_behalf, None, "the player opened the chest");
    inter.queue_on_behalf(vec![UiRequest::Use(corpse)]);
    inter.run_ui_requests(&mut game, false, ServerTime(3.0));
    inter.queue(vec![], vec![UiRequest::Use(corpse)]);
    inter.run_ui_requests(&mut game, false, ServerTime(4.0));
    assert_eq!(game.used_on_behalf, None, "the player opened it again");
}

/// The player selecting an item has it assessed again on the next tick; a plugin or automation
/// selecting it (an item buff naming its target) does not.
#[test]
fn only_the_player_s_selection_of_an_item_asks_for_a_new_assessment() {
    use pyreal_client_model::{RecordingRequests, RecordingSink, Request, Weenie};
    let (ring, sword) = (ObjectId(0x8000_0001), ObjectId(0x8000_0002));
    let mut game = pyreal_client_model::World::new();
    for id in [ring, sword] {
        let mut w = Weenie::new(id);
        w.pwd.obj_type = pyreal_rules::weenie::item_type::JEWELRY;
        game.tables.weenies.insert(id, w);
    }
    let mut inter = Interaction::new();
    let (mut req, mut out) = (RecordingRequests::default(), RecordingSink::default());
    inter.queue_on_behalf(vec![UiRequest::Select(ring)]);
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    game.use_time(ServerTime(1.0), &mut out, &mut req);
    inter.queue(vec![], vec![UiRequest::Select(sword)]);
    inter.run_ui_requests(&mut game, false, ServerTime(2.0));
    game.use_time(ServerTime(2.0), &mut out, &mut req);
    let asked: Vec<ObjectId> = req
        .0
        .iter()
        .filter_map(|r| match r {
            Request::Appraise(a) => Some(a.target),
            _ => None,
        })
        .collect();
    assert_eq!(asked, vec![sword]);
}

/// A key used on a chest: the click on the chest arms a pick that waits for the drawn picture,
/// and the next frame's leave of the target mode must not drop the targeted use before that pick
/// names the chest. The developer's first click on the Grand Casino Chest sent nothing this way.
#[test]
fn a_target_click_still_waiting_for_the_picture_keeps_the_targeted_use() {
    use pyreal_client_model::weenie::Weenie;
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const KEY: ObjectId = ObjectId(0x8002_4D62);
    const CHEST: ObjectId = ObjectId(0x7A9B_2014);
    let mut game = pyreal_client_model::World::new();
    game.player = Some(PLAYER);
    game.tables.weenies.insert(PLAYER, Weenie::new(PLAYER));
    let mut key = Weenie::new(KEY);
    key.pwd.name = "Grand Casino Key".into();
    key.pwd.obj_type = 0x4000;
    key.pwd.container_id = Some(PLAYER);
    key.pwd.useability = Some(0x0020_0008);
    key.pwd.target_type = Some(0x280);
    game.tables.weenies.insert(KEY, key);
    let mut chest = Weenie::new(CHEST);
    chest.pwd.name = "Grand Casino Chest".into();
    chest.pwd.obj_type = 0x200;
    chest.pwd.bitfield = pyreal_rules::weenie::bitfield::STUCK;
    chest.pwd.useability = Some(0x30);
    game.tables.weenies.insert(CHEST, chest);

    let mut inter = Interaction::new();
    inter.queue(vec![], vec![UiRequest::Use(KEY)]);
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert_eq!(inter.target_mode(), TargetMode::UseTarget);
    let _ = inter.take_pending_requests();

    // The click on the chest arms a pick that waits for the picture.
    inter.wrapper_mouse(
        UiMouseEvent {
            action: 7,
            start: true,
            x: 30,
            y: 30,
            over: None,
        },
        (800, 600),
        true,
    );
    assert!(inter.pick.looking_for_object());
    // The next frame's use-time runs before the picture answers.
    inter.run_leave_target_mode();
    assert_eq!(inter.target_mode(), TargetMode::UseTarget, "left too early");

    inter.on_world_object_found(CHEST, &mut game, ServerTime(1.1));
    let sent = inter.take_pending_requests();
    assert!(
        matches!(
            sent.as_slice(),
            [Request::UseWithTargetEvent(m)] if m.object == KEY && m.target == CHEST
        ),
        "{sent:?}"
    );
    // With the pick answered, the click's leave runs.
    inter.run_leave_target_mode();
    assert_eq!(inter.target_mode(), TargetMode::None);
}

/// Behaviour: plugins.events.the-players-pick-in-the-world-tells-the-object-and-leaves-the-selection
#[test]
fn a_pick_for_plugins_is_kept_for_them_and_neither_selects_nor_lights_the_object() {
    let mut game = pyreal_client_model::World::new();
    let target = ObjectId(42);
    game.tables
        .weenies
        .insert(target, pyreal_client_model::weenie::Weenie::new(target));
    game.selected = Some(ObjectId(99));
    let mut inter = Interaction::new();
    inter.note_cursor((100, 100));
    assert!(inter.pick_for_plugins((800, 600)));
    assert_eq!(inter.reason, SearchReason::PluginPick);
    // A click's search can't take its place while it is in flight.
    assert!(!inter.pick_for_plugins((800, 600)));
    inter.pick.set_found_object(target, 1);
    inter.on_world_object_found(target, &mut game, ServerTime(1.0));
    assert_eq!(inter.reason, SearchReason::None);
    assert_eq!(game.selected, Some(ObjectId(99)));
    assert!(inter.take_pending_lighting().is_empty());
    assert!(inter.pending_requests().is_empty());
    assert_eq!(inter.take_plugin_picks(), vec![target]);
    assert!(inter.take_plugin_picks().is_empty());
    // Over nothing: no pick is told.
    assert!(inter.pick_for_plugins((800, 600)));
    inter.on_world_object_found(ObjectId(0), &mut game, ServerTime(2.0));
    assert!(inter.take_plugin_picks().is_empty());
    // Off the game's view (a window over it): no search starts.
    inter.note_pointer_over_game_view(false);
    assert!(!inter.pick_for_plugins((800, 600)));
}

/// Behaviour: plugins.events.a-selection-change-says-who-made-it
#[test]
fn a_click_in_the_world_selects_as_the_mouse_and_the_object_going_away_clears_as_the_client() {
    use pyreal_client_model::selection::SelectionSource;
    let mut game = pyreal_client_model::World::new();
    let target = ObjectId(42);
    game.tables
        .weenies
        .insert(target, pyreal_client_model::weenie::Weenie::new(target));
    assert_eq!(game.selection_source, SelectionSource::Unknown);
    let mut inter = Interaction::new();
    inter.reason = SearchReason::Select;
    inter.pick.set_found_object(target, 1);
    inter.on_world_object_found(target, &mut game, ServerTime(1.0));
    assert_eq!(game.selected, Some(target));
    assert_eq!(game.selection_source, SelectionSource::Mouse);
    // What the client changes after the click is its own again.
    assert_eq!(game.selecting_for, SelectionSource::Client);
    game.delete_object_with_dispatch(target, ServerTime(2.0), &mut |_, _| {});
    assert_eq!(game.selected, None);
    assert_eq!(game.selection_source, SelectionSource::Client);
}

/// RynthSuite's Clear Busy: the busy state ends, the body is stopped, and the count is said.
#[test]
fn clear_busy_ends_the_busy_state_stops_the_body_and_says_the_count() {
    let mut game = pyreal_client_model::World::new();
    game.raise_busy_for_use();
    let mut inter = Interaction::new();
    inter.queue(vec![], vec![UiRequest::ClearBusy]);
    assert!(inter
        .run_ui_requests(&mut game, false, ServerTime(1.0))
        .is_empty());
    assert_eq!(game.magic.busy_count, 0);
    assert!(inter.take_stop_completely(), "the body is stopped");
    let lines: Vec<String> = game.scroll.drain().into_iter().map(|l| l.body).collect();
    assert_eq!(
        lines,
        ["RynthSuite: the busy state was cleared (1 before, 0 now)."]
    );
}

/// Armor covering two slots, put on through the inventory's own request: on both of them with
/// `wear_armor`, and on the first one without.
#[test]
fn armor_is_worn_whole_only_when_the_request_wears_armor() {
    use pyreal_client_contract::view::InventoryIntent;
    use pyreal_rules::slots::loc;
    let (player, item) = (ObjectId(1), ObjectId(2));
    let whole = loc::CHEST_ARMOR | loc::ABDOMEN_ARMOR;
    for (wear_armor, at) in [(true, whole), (false, loc::CHEST_ARMOR)] {
        let mut game = pyreal_client_model::World::new();
        game.player = Some(player);
        game.tables
            .weenies
            .insert(player, pyreal_client_model::Weenie::new(player));
        let mut armor = pyreal_client_model::Weenie::new(item);
        armor.pwd.container_id = Some(player);
        armor.pwd.valid_locations = Some(whole);
        game.tables.weenies.insert(item, armor);
        let mut interaction = Interaction::new();
        interaction.queue(
            vec![],
            vec![UiRequest::Inventory(InventoryIntent::Wield {
                item,
                wear_armor,
            })],
        );
        interaction.run_ui_requests(&mut game, false, ServerTime(0.0));
        let sent = interaction.take_pending_requests();
        assert!(
            matches!(sent.as_slice(), [Request::GetAndWieldItem(w)] if w.item == item && w.slot == at),
            "{wear_armor}: {sent:?}"
        );
    }
}

/// A plugin's item request for an item that left the world is not sent and takes no lock.
#[test]
fn an_item_that_left_the_world_is_not_asked_for() {
    use pyreal_client_contract::view::InventoryIntent;
    let (player, item) = (ObjectId(1), ObjectId(2));
    for there in [true, false] {
        for intent in [
            InventoryIntent::PutInContainer {
                item,
                container: player,
                place: 0,
            },
            InventoryIntent::Drop { item },
        ] {
            let mut game = pyreal_client_model::World::new();
            game.player = Some(player);
            for id in [player, item].into_iter().take(1 + usize::from(there)) {
                let w = pyreal_client_model::Weenie::new(id);
                game.tables.weenies.insert(id, w);
            }
            let mut interaction = Interaction::new();
            interaction.queue(vec![], vec![UiRequest::Inventory(intent)]);
            interaction.run_ui_requests(&mut game, false, ServerTime(0.0));
            let sent = interaction.take_pending_requests();
            assert_eq!(sent.len(), usize::from(there), "{sent:?}");
            assert_eq!(game.request_lock.is_idle(), !there);
        }
    }
}

/// A recorded retail `0x01A1` body (`long-solo-play` blob 4426), with the sections retail can add
/// and the recording lacks: shortcuts, desired components, the generic qualities, option bits this
/// build does not model, and another client's own gameplay options.
fn retail_module() -> pyreal_protocol::login::PlayerModule {
    use pyreal_protocol::archive::PackedHash;
    use pyreal_protocol::login::{GenericQualitiesData, PlayerModule, ShortCutData};
    use pyreal_protocol::property::{BaseProperty, BasePropertyValue};
    const RECORDED: &str = concat!(
        "600600004aa5c450070000001800000023000000e70500001b0000000600000019000000",
        "1200000000000000000000000000000000000000000000000000000000000000ff3f0000008794020200000000018c00",
        "00108c000010110000008b00001000008b00001000008b00001000008b00001000008b00001000008b00001000048600",
        "0010860000101c0000008700001087000010070100008800001088000010620200008900001089000010780000008b00",
        "001000008b00001000048600001086000010000000008700001087000010f401000088000010880000109a0100008900",
        "001089000010640000008b00001000028600001086000010e80100008700001087000010810000008b00001000008b00",
        "001000008b00001000008b00001000018a0000108a000010008b00001000008b00001000008b00001000008b00001000",
        "00000000",
    );
    let bytes: Vec<u8> = (0..RECORDED.len() / 2)
        .map(|i| u8::from_str_radix(&RECORDED[i * 2..i * 2 + 2], 16).unwrap())
        .collect();
    let mut m = PlayerModule::read(&mut pyreal_protocol::Reader::new(&bytes)).unwrap();
    m.options |= 0x8000_0000;
    m.options2 |= 0x8000_0000;
    m.shortcuts = Some(
        [(0, 0x8000_1234), (17, 0x8000_5678)]
            .map(|(index, id)| ShortCutData {
                index,
                object_id: ObjectId(id),
                spell_id: 0,
            })
            .to_vec(),
    );
    m.desired_comps = Some(PackedHash {
        table_size: 0x100,
        entries: vec![(0x2B1, 50), (0x2B9, 120)],
    });
    m.generic_qualities = Some(GenericQualitiesData {
        flags: 0x1,
        option_ints: Some(PackedHash {
            table_size: 0x40,
            entries: vec![(3, 9)],
        }),
        option_bools: None,
        option_floats: None,
        option_strings: None,
    });
    let theirs = [
        (0x1000_0011, BasePropertyValue::Bool(true)),
        (0x1000_0015, BasePropertyValue::Integer(-7)),
        (KEYMAP_FILENAME, BasePropertyValue::String("theirs".into())),
    ];
    let options = m.gameplay_options.as_mut().unwrap();
    options.properties.entries.extend(theirs.map(|(id, value)| {
        (
            id,
            BaseProperty {
                name: id,
                value: Some(value),
            },
        )
    }));
    m
}

/// `UI_Keyboard_KeymapFilename`, retail's one text property about the keyboard.
const KEYMAP_FILENAME: u32 = 0x1000_0020;

#[test]
fn another_client_s_module_goes_back_as_it_came_apart_from_the_player_s_own_changes() {
    use pyreal_protocol::login::{player_module_flags as f, ShortCutData};
    let came = retail_module();
    let mut game = pyreal_client_model::World::new();
    game.player_system.apply_player_module(&came);
    // With nothing changed: every section as it came, under the flags retail packs.
    let mut expected = came;
    expected.option_flags = 0x0660 | f::SHORTCUT | f::DESIRED_COMPS | f::GENERIC_QUALITIES_DATA;
    assert_eq!(sent_and_read_back(&game), expected);

    // One change of each kind.
    let added = ShortCutData {
        index: 4,
        object_id: ObjectId(0x8000_9ABC),
        spell_id: 0,
    };
    let mut inter = Interaction::new();
    inter.queue(
        Vec::new(),
        vec![UiRequest::SetSpellbookFilter { mask: 0x0F }],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    let player = &mut game.player_system;
    assert!(player.add_shortcut(added));
    assert!(player.add_spell_favorite(0x77, 0, 7));
    assert!(player.set_desired_comp_level(0x2B1, 75));
    assert!(player.set_desired_comp_level(0x2C0, 10));

    expected.spell_filters = 0x0F;
    expected.shortcuts.as_mut().unwrap().insert(1, added);
    expected.spell_bars[7] = vec![0x77];
    let comps = &mut expected.desired_comps.as_mut().unwrap().entries;
    comps[0].1 = 75;
    comps.push((0x2C0, 10));
    assert_eq!(sent_and_read_back(&game), expected);

    // The amounts cleared: the section goes, and the rest stands.
    game.player_system.clear_desired_comps();
    let back = sent_and_read_back(&game);
    assert_eq!(back.desired_comps, None);
    assert_eq!(back.option_flags & f::DESIRED_COMPS, 0);
    assert_eq!(back.generic_qualities, expected.generic_qualities);
}

#[test]
fn a_wanted_mana_stone_count_is_kept_by_the_game_and_never_sent() {
    let mut game = pyreal_client_model::World::new();
    let mut inter = Interaction::new();
    let wants = [(2435, 5), (691, 5001), (9060, 2), (9060, 0)];
    inter.queue(
        vec![],
        wants
            .map(|(wcid, level)| UiRequest::SetManaStoneWanted { wcid, level })
            .to_vec(),
    );
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    assert!(inter.take_pending_requests().is_empty());
    let kept: Vec<_> = game.player_system.mana_stones_wanted().iter().collect();
    assert_eq!(kept, [(&2435, &5)]);
}

/// A plugin's or RynthSuite's wield of a ring or bracelet with one side taken goes on the free
/// one, as the client's own double-click does, instead of taking the worn one off.
#[test]
fn a_plugins_wield_of_a_second_ring_or_bracelet_goes_on_the_free_side() {
    use pyreal_client_contract::view::InventoryIntent;
    use pyreal_client_model::weenie::Weenie;
    use pyreal_rules::slots::loc;
    const PLAYER: ObjectId = ObjectId(0x5000_0001);
    const ITEM: ObjectId = ObjectId(0x8000_0010);
    let rings = (loc::FINGER_WEAR_RIGHT, loc::FINGER_WEAR_LEFT);
    let wrists = (loc::WRIST_WEAR_RIGHT, loc::WRIST_WEAR_LEFT);
    for (worn, free) in [rings, (rings.1, rings.0), wrists, (wrists.1, wrists.0)] {
        // `wear_armor` is false for RynthSuite's wields.
        for wear_armor in [true, false] {
            let mut game = pyreal_client_model::World::new();
            game.player = Some(PLAYER);
            game.tables.weenies.insert(PLAYER, Weenie::new(PLAYER));
            game.tables.inventories.insert(
                PLAYER,
                pyreal_client_model::objects::ObjectInventory::new(PLAYER),
            );
            let mut item = Weenie::new(ITEM);
            item.pwd.name = "Ring".to_owned();
            item.pwd.container_id = Some(PLAYER);
            item.pwd.valid_locations = Some(worn | free);
            game.tables.weenies.insert(ITEM, item);
            game.inventory_mask = worn;
            let mut inter = Interaction::new();
            inter.queue_on_behalf(vec![UiRequest::Inventory(InventoryIntent::Wield {
                item: ITEM,
                wear_armor,
            })]);
            inter.run_ui_requests(&mut game, true, ServerTime(1.0));
            assert!(
                inter.pending_requests().iter().any(|r| matches!(
                    r,
                    Request::GetAndWieldItem(m) if m.item == ITEM && m.slot == free
                )),
                "worn {worn:#x}, wear_armor {wear_armor}: it goes on {free:#x}: {:?}",
                inter.pending_requests()
            );
        }
    }
}

/// The player with a gold ring, an iron helm in the pack and a sack of gold and iron things, the
/// salvage window open; the character's Salvage Multiple option is `option_on`.
fn salvaging_world(option_on: bool) -> pyreal_client_model::World {
    use pyreal_client_model::objects::ObjectInventory;
    use pyreal_client_model::weenie::Weenie;
    let me = ObjectId(0x5000_0001);
    let mut game = pyreal_client_model::World::new();
    game.player = Some(me);
    game.player_system.module = Some(Default::default());
    game.player_system
        .options
        .set(option::SALVAGE_MULTIPLE, option_on);
    game.tables.weenies.insert(me, Weenie::new(me));
    for (id, parent, material) in [
        (0x11, me.0, 0x3C),
        (0x12, me.0, 0x3D),
        (0x13, me.0, 0),
        (0x14, 0x13, 0x3C),
        (0x15, 0x13, 0x3D),
    ] {
        let mut item = Weenie::new(ObjectId(id));
        item.valid = true;
        item.pwd.container_id = Some(ObjectId(parent));
        item.pwd.material_type = (material != 0).then_some(material);
        game.tables.weenies.insert(ObjectId(id), item);
    }
    let mut sack = ObjectInventory::new(ObjectId(0x13));
    sack.items = vec![ObjectId(0x14), ObjectId(0x15)];
    game.tables.inventories.insert(ObjectId(0x13), sack);
    game.salvage.open(ObjectId(0x99));
    game
}

/// What the salvage window holds after `from` adds the ring, the helm and the sack.
fn salvage_added(game: &mut pyreal_client_model::World, from: SelectionSource) -> Vec<u32> {
    use pyreal_client_contract::panels::salvage::SalvageAction;
    let mut inter = Interaction::new();
    inter.queue_from(
        [0x11, 0x12, 0x13].map(|id| UiRequest::SalvageList(SalvageAction::Add(ObjectId(id)))),
        from,
    );
    inter.run_ui_requests(game, false, ServerTime(1.0));
    assert!(inter.pending_requests().is_empty(), "nothing is sent yet");
    game.salvage_list_view().items.iter().map(|i| i.0).collect()
}

#[test]
fn the_salvage_window_mixes_materials_while_the_character_s_option_is_on() {
    use pyreal_client_contract::panels::salvage::SalvageAction;
    use pyreal_client_contract::PlayerOption;
    for from in [
        SelectionSource::Mouse,
        SelectionSource::Hook(None),
        SelectionSource::Unknown,
    ] {
        let one = salvage_added(&mut salvaging_world(false), from);
        assert_eq!(one, [0x11, 0x14], "{from:?}");
        let all = salvage_added(&mut salvaging_world(true), from);
        assert_eq!(all, [0x11, 0x12, 0x14, 0x15], "{from:?}");
    }
    // Turned on from the settings, it holds for the next item, and one request takes them all.
    let mut game = salvaging_world(false);
    let mut inter = Interaction::new();
    inter.queue(
        vec![],
        vec![UiRequest::SetPlayerOption(
            PlayerOption::SalvageMultiple,
            true,
        )],
    );
    inter.run_ui_requests(&mut game, false, ServerTime(1.0));
    salvage_added(&mut game, SelectionSource::Mouse);
    inter.queue(vec![], vec![UiRequest::SalvageList(SalvageAction::Submit)]);
    inter.run_ui_requests(&mut game, false, ServerTime(2.0));
    let sent = inter.take_pending_requests();
    let [Request::CreateTinkeringTool(m)] = &sent[..] else {
        panic!("{sent:?}");
    };
    assert_eq!(m.tool, ObjectId(0x99));
    assert_eq!(m.items, [0x15, 0x14, 0x12, 0x11].map(ObjectId));
}
