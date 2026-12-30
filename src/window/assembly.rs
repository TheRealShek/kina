//! Constructs the application widgets, static menus, styling, and initial signal wiring.

use super::*;

impl App {
    /// Assemble the single Workspace and wire widget adapters to typed actions.
    pub(crate) fn new(gtk_app: &gtk::Application, config: Config) -> Rc<App> {
        let win = gtk::ApplicationWindow::builder()
            .application(gtk_app)
            .title("Kina")
            .decorated(false)
            .build();

        apply_css(&config.background);
        register_icons(&WidgetExt::display(&win));

        let view = ImageView::default();
        view.set_focusable(true);
        view.set_accessible_role(gtk::AccessibleRole::Group);
        view.update_property(&[gtk::accessible::Property::Label("Media viewer")]);
        view.set_default_fit_actual(config.fit == FitMode::Actual);

        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&view));

        let (status_area, status, status_hint) = build_status_area();
        overlay.add_overlay(&status_area);

        // Navigation arrows (FR-3.1).
        let prev_btn = osd_button(
            "kina-go-previous-symbolic",
            &Action::Previous.detailed_name(),
            "Previous image",
        );
        prev_btn.set_halign(gtk::Align::Start);
        prev_btn.set_valign(gtk::Align::Center);
        overlay.add_overlay(&prev_btn);
        let next_btn = osd_button(
            "kina-go-next-symbolic",
            &Action::Next.detailed_name(),
            "Next image",
        );
        next_btn.set_halign(gtk::Align::End);
        next_btn.set_valign(gtk::Align::Center);
        overlay.add_overlay(&next_btn);

        let (info_bar, info_separator, name_label, pos_label, metadata_box) = build_info_bar();
        overlay.add_overlay(&info_bar);

        // Less frequent commands remain discoverable without making the
        // primary strip permanent or wide (FR-6.5, NFR-5.2).
        let overflow_menu = gio::Menu::new();
        let markup_context_menu = gio::Menu::new();
        let audio_menu = gio::Menu::new();
        let audio_context_menu = gio::Menu::new();
        let subtitle_context_menu = gio::Menu::new();
        let (more_menu, context_model) = viewer_menu_models(
            &overflow_menu,
            &markup_context_menu,
            &audio_context_menu,
            &subtitle_context_menu,
        );
        let more_btn = gtk::MenuButton::builder()
            .icon_name("kina-view-more-symbolic")
            .tooltip_text("More controls")
            .build();
        defer_menu(&more_btn, &more_menu);
        more_btn.add_css_class("flat");
        let window_controls = build_window_controls(&more_btn);
        overlay.add_overlay(&window_controls);

        // Bottom contextual rail (FR-6.2).
        let control_bar = gtk::Box::new(gtk::Orientation::Vertical, 6);
        control_bar.set_halign(gtk::Align::Center);
        control_bar.set_valign(gtk::Align::End);
        control_bar.set_margin_bottom(12);
        control_bar.set_margin_start(12);
        control_bar.set_margin_end(12);

        let (markup_hint_revealer, markup_hint, markup_shortcut_label) = build_markup_status_cue();
        markup_hint.set_accessible_role(gtk::AccessibleRole::Status);
        control_bar.append(&markup_hint_revealer);

        let inspector = build_markup_inspector();
        control_bar.append(&inspector.revealer);

        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        bar.add_css_class("osd-surface");
        bar.add_css_class("osd-bar");
        bar.set_halign(gtk::Align::Center);
        control_bar.append(&bar);

        let controls_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(280)
            .hhomogeneous(false)
            .vhomogeneous(false)
            .interpolate_size(true)
            .build();
        bar.append(&controls_stack);

        let normal_controls = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        controls_stack.add_named(&normal_controls, Some("normal"));

        // Video transport: seek bar + position, hidden for images
        // (FR-10.5). The position tick runs only while this is visible.
        let seek_bar = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.01);
        seek_bar.set_size_request(SEEK_BAR_MAX_WIDTH, -1);
        seek_bar.set_draw_value(false);
        // `with_range` derives round-digits from the step increment, which
        // would quantise the thumb to 1 % of the duration — 36 s of a
        // one-hour video. Scrubbing has to be continuous.
        seek_bar.set_round_digits(-1);
        seek_bar.update_property(&[
            gtk::accessible::Property::Label("Playback position"),
            gtk::accessible::Property::ValueText("Duration unknown"),
        ]);
        let time_label = gtk::Label::new(None);
        time_label.add_css_class("dim");
        // Reserve "0:00 / 0:00" so the bar does not twitch every time a
        // digit rolls over; longer runtimes grow it once and settle.
        time_label.set_width_chars(11);
        let seek_group = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        seek_group.append(&seek_bar);
        seek_group.append(&time_label);

        let play_btn = bar_button(
            "kina-media-playback-pause-symbolic",
            &Action::PlayPause.detailed_name(),
            "Play / pause",
        );
        let speed = build_speed_button();
        let audio = build_audio_button();
        let speed_menu = playback_speed_menu();

        let subtitle_menu = gio::Menu::new();
        let tracks_menu = gio::Menu::new();
        let tracks_icon = gtk::Image::from_icon_name("kina-media-view-subtitles-symbolic");
        tracks_icon.set_halign(gtk::Align::Center);
        tracks_icon.set_valign(gtk::Align::Center);
        let tracks_active_dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        tracks_active_dot.add_css_class("status-dot");
        tracks_active_dot.set_halign(gtk::Align::End);
        tracks_active_dot.set_valign(gtk::Align::Start);
        tracks_active_dot.set_visible(false);
        let tracks_overlay = gtk::Overlay::new();
        tracks_overlay.set_halign(gtk::Align::Center);
        tracks_overlay.set_valign(gtk::Align::Center);
        tracks_overlay.set_child(Some(&tracks_icon));
        tracks_overlay.add_overlay(&tracks_active_dot);
        let tracks_btn = gtk::MenuButton::builder()
            .child(&tracks_overlay)
            .tooltip_text("Subtitles and audio tracks")
            .build();
        defer_menu(&tracks_btn, &tracks_menu);
        tracks_btn.set_always_show_arrow(false);
        tracks_btn.add_css_class("flat");

        let transport = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let video_top_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        video_top_row.set_halign(gtk::Align::Center);
        video_top_row.set_visible(false);
        let video_main_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        video_main_row.set_halign(gtk::Align::Center);
        video_main_row.append(&play_btn);
        video_main_row.append(&seek_group);
        video_main_row.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        video_main_row.append(&speed.button);
        video_main_row.append(&audio.button);
        video_main_row.append(&tracks_btn);
        transport.append(&video_top_row);
        transport.append(&video_main_row);
        transport.set_visible(false);
        normal_controls.append(&transport);

        let photo = build_photo_controls();
        normal_controls.append(&photo.container);

        let markup = build_markup_controls();
        controls_stack.add_named(&markup.controls, Some("markup"));

        control_bar.set_visible(false);
        overlay.add_overlay(&control_bar);

        // Zoom / edge-cue indicator (FR-4.4, FR-3.3).
        let indicator = gtk::Label::new(None);
        indicator.add_css_class("indicator");
        indicator.add_css_class("invisible");
        indicator.set_halign(gtk::Align::Center);
        indicator.set_valign(gtk::Align::Start);
        indicator.set_can_target(false);
        overlay.add_overlay(&indicator);

        let (toast_revealer, toast_label, toast_undo) = build_toast();
        overlay.add_overlay(&toast_revealer);

        let markup_text_entry = gtk::Entry::new();
        markup_text_entry.set_placeholder_text(Some("Label… (Enter confirms)"));
        markup_text_entry.set_halign(gtk::Align::Start);
        markup_text_entry.set_valign(gtk::Align::Start);
        markup_text_entry.set_width_chars(18);
        markup_text_entry.add_css_class("osd-surface");
        markup_text_entry.add_css_class("markup-text-entry");
        markup_text_entry.set_visible(false);
        overlay.add_overlay(&markup_text_entry);

        win.set_child(Some(&overlay));

        for widget in [
            prev_btn.upcast_ref::<gtk::Widget>(),
            next_btn.upcast_ref(),
            info_bar.upcast_ref(),
            window_controls.upcast_ref(),
            control_bar.upcast_ref(),
        ] {
            widget.add_css_class("chrome");
            widget.add_css_class("invisible");
            widget.set_can_target(false);
        }

        let subtitle_action = gio::SimpleAction::new_stateful(
            Action::SubtitleSelect.name(),
            Some(glib::VariantTy::STRING),
            &"auto".to_variant(),
        );
        let audio_action = gio::SimpleAction::new_stateful(
            Action::AudioSelect.name(),
            Some(glib::VariantTy::STRING),
            &"auto".to_variant(),
        );
        let speed_action = gio::SimpleAction::new_stateful(
            Action::SpeedSet.name(),
            Some(glib::VariantTy::DOUBLE),
            &1.0_f64.to_variant(),
        );
        let app = Rc::new(App {
            win: win.clone(),
            view: view.clone(),
            navigation: RefCell::new(Navigation::default()),
            monitor: RefCell::new(None),
            fs_queries: RefCell::new(FsQueryVersions::default()),
            handoff: RefCell::new(None),
            fs_refresh_timer: TimerSlot::default(),
            open_scans: RefCell::new(open::ScanQueue::default()),
            sidecar_scans: RefCell::new(open::ScanQueue::default()),
            subtitle_attachments: RefCell::new(open::ScanQueue::default()),
            media: RefCell::new(MediaState::Empty),
            animation: RefCell::new(None),
            animation_btn: photo.animation_btn,
            cache: loader::Cache::new(16, cache_budget_bytes(config.cache_budget_mb)),
            decodes: RefCell::new(loader::Scheduler::default()),
            opening: RefCell::new(None),
            editable_mimes: RefCell::new(None),
            player: RefCell::new(None),
            video_init: RefCell::new(None),
            operations: RefCell::new(OperationCoordinator::default()),
            presented: Cell::new(false),
            status_area,
            status,
            status_hint,
            info_bar: info_bar.clone(),
            info_separator,
            name_label,
            pos_label,
            metadata_box,
            metadata_position_value: RefCell::new(None),
            metadata_request_id: Cell::new(0),
            metadata_cancellable: RefCell::new(None),
            prev_btn: prev_btn.clone(),
            next_btn: next_btn.clone(),
            controls_stack,
            normal_controls,
            photo_controls: photo.container,
            animation_separator: photo.animation_separator,
            zoom_label: photo.zoom_label,
            zoom_scale: photo.zoom_scale.clone(),
            zoom_value_label: photo.zoom_value_label,
            zoom_pills: photo.zoom_pills.clone(),
            updating_zoom_scale: Cell::new(false),
            rotate_ccw_btn: photo.rotate_ccw_btn,
            rotation_revealer: photo.rotation_revealer,
            rotation_controls: photo.rotation_controls,
            rotation_controls_separator: photo.rotation_controls_separator,
            rotation_status_label: photo.rotation_status_label,
            reset_rotation_btn: photo.reset_rotation_btn.clone(),
            markup_separator: photo.markup_separator,
            markup_btn: photo.markup_btn,
            markup_hint_revealer,
            markup_hint,
            markup_shortcut_label,
            markup_inspector_revealer: inspector.revealer,
            markup_inspector_tool_label: inspector.tool_label,
            markup_swatch_row: inspector.swatch_row,
            markup_swatch_sep: inspector.swatch_sep,
            markup_color_btns: inspector.color_btns.clone(),
            markup_size_box: inspector.size_box,
            markup_size_btns: inspector.size_btns.clone(),
            markup_box_style_sep: inspector.box_style_sep,
            markup_box_style_box: inspector.box_style_box,
            markup_box_outline_btn: inspector.box_outline_btn.clone(),
            markup_box_fill_btn: inspector.box_fill_btn.clone(),
            markup_redact_mode_box: inspector.redact_mode_box,
            markup_redact_mode_btns: inspector.redact_mode_btns.clone(),
            markup_redact_str_sep: inspector.redact_str_sep,
            markup_redact_str_box: inspector.redact_str_box,
            markup_redact_soft_btn: inspector.redact_soft_btn.clone(),
            markup_redact_strong_btn: inspector.redact_strong_btn.clone(),
            markup_text_style_sep: inspector.text_style_sep,
            markup_text_style_box: inspector.text_style_box,
            markup_text_pill_btn: inspector.text_pill_btn.clone(),
            markup_text_plain_btn: inspector.text_plain_btn.clone(),
            markup_controls: markup.controls,
            markup_controls_separator: markup.separator,
            markup_tool_btns: markup.tool_btns.clone(),
            markup_copy_split: markup.copy_split,
            markup_copy_label: markup.copy_label,
            markup_text_entry,
            markup_text_anchor: Cell::new(None),
            updating_markup_style: Cell::new(false),
            transport,
            video_top_row,
            video_main_row,
            seek_group,
            play_btn,
            audio_icon: audio.icon,
            mute_btn: audio.mute_btn,
            volume_scale: audio.volume_scale.clone(),
            volume_value_label: audio.volume_value_label,
            updating_volume_scale: Cell::new(false),
            speed_btn: speed.button.clone(),
            speed_label: speed.label,
            speed_pills: speed.pills,
            speed_menu,
            displayed_rate: Cell::new(1.0),
            speed_action,
            tracks_btn: tracks_btn.clone(),
            tracks_active_dot,
            tracks_subtitle_active: Cell::new(false),
            tracks_audio_custom: Cell::new(false),
            tracks_menu,
            overflow_menu,
            narrow_image: Cell::new(false),
            narrow_video_seek_wrapped: Cell::new(false),
            narrow_video_speed_overflow: Cell::new(false),
            narrow_video_tracks_overflow: Cell::new(false),
            markup_context_menu,
            audio_menu,
            audio_context_menu,
            audio_action,
            subtitle_menu,
            subtitle_context_menu,
            subtitle_action,
            save_btn: photo.save_btn,
            fitted_for: Cell::new(None),
            control_bar: control_bar.clone(),
            seek_bar,
            time_label,
            clock_seconds: Cell::new(None),
            seek_seconds: Cell::new(None),
            transport_tick: RefCell::new(None),
            scrubbing: Cell::new(false),
            pointer_on_chrome: Cell::new(false),
            pointer_on_status: Cell::new(false),
            open_menus: Cell::new(0),
            pointer: Cell::new((0.0, 0.0)),
            inhibit_cookie: Cell::new(None),
            wayland_idle: RefCell::new(None),
            idle_probe_running: Cell::new(false),
            shutting_down: Cell::new(false),
            sized_from_media: Cell::new(false),
            pending_media_size: Cell::new(None),
            indicator,
            toast_revealer,
            toast_label,
            toast_undo,
            toast_undo_id: Cell::new(None),
            overlay,
            help: OnceCell::new(),
            help_previous_focus: RefCell::new(None),
            forwarded_key_targets: RefCell::new(BTreeMap::new()),
            chrome: vec![
                prev_btn.upcast(),
                next_btn.upcast(),
                info_bar.clone().upcast(),
                window_controls.upcast(),
                control_bar.upcast(),
            ],
            chrome_timer: TimerSlot::default(),
            indicator_timer: TimerSlot::default(),
            toast_timer: TimerSlot::default(),
            undo_timer: TimerSlot::default(),
            loading_timer: TimerSlot::default(),
            svg_timer: TimerSlot::default(),
            svg_renders: RefCell::new(ScanQueue::default()),
            markup_action: gio::SimpleAction::new(Action::Markup.name(), None),
            markup_box_action: gio::SimpleAction::new(Action::MarkupBox.name(), None),
            markup_arrow_action: gio::SimpleAction::new(Action::MarkupArrow.name(), None),
            markup_pen_action: gio::SimpleAction::new(Action::MarkupPen.name(), None),
            markup_highlight_action: gio::SimpleAction::new(Action::MarkupHighlight.name(), None),
            markup_redact_action: gio::SimpleAction::new(Action::MarkupRedact.name(), None),
            markup_text_action: gio::SimpleAction::new(Action::MarkupText.name(), None),
            markup_copy_action: gio::SimpleAction::new(Action::MarkupCopy.name(), None),
            markup_copy_close_action: gio::SimpleAction::new(
                Action::MarkupCopyAndClose.name(),
                None,
            ),
            markup_save_copy_action: gio::SimpleAction::new(Action::MarkupSaveCopy.name(), None),
            markup_clear_action: gio::SimpleAction::new(Action::MarkupClear.name(), None),
            save_action: gio::SimpleAction::new(Action::Save.name(), None),
            undo_action: gio::SimpleAction::new(Action::Undo.name(), None),
            cfg: config,
        });

        app.setup_actions(gtk_app);
        app.setup_controllers();
        app.connect_window_signals(
            &info_bar,
            &photo.zoom_btn,
            &photo.zoom_scale,
            &photo.zoom_pills,
            &photo.reset_rotation_btn,
            &more_btn,
            &tracks_btn,
            &speed.button,
            &audio.button,
            &markup.copy_menu_btn,
            &audio.volume_scale,
            context_model,
        );
        app.connect_markup_inspector_signals();

        app
    }

    #[allow(clippy::too_many_arguments)]
    fn connect_window_signals(
        self: &Rc<Self>,
        info_bar: &gtk::MenuButton,
        zoom_btn: &gtk::MenuButton,
        zoom_scale: &gtk::Scale,
        zoom_pills: &ZoomPills,
        reset_rotation_btn: &gtk::Button,
        more_btn: &gtk::MenuButton,
        tracks_btn: &gtk::MenuButton,
        speed_btn: &gtk::MenuButton,
        audio_btn: &gtk::MenuButton,
        markup_copy_menu_btn: &gtk::MenuButton,
        volume_scale: &gtk::Scale,
        context_model: gio::Menu,
    ) {
        let app = self;
        // Every close route eventually emits close-request, including the
        // window manager and the typed close/escape actions. Tear playback
        // down while GTK's main loop and GStreamer libraries are still fully
        // alive; waiting for `Player::drop` can race process-wide destructors.
        app.win.connect_close_request(clone!(
            #[strong(rename_to = app)]
            app,
            move |_| {
                app.shutdown();
                glib::Propagation::Proceed
            }
        ));

        app.win.connect_suspended_notify(clone!(
            #[weak]
            app,
            move |win| {
                if let Some(playback) = app.animation.borrow().as_ref() {
                    playback.suspend(win.is_suspended());
                }
            }
        ));
        info_bar.connect_active_notify(clone!(
            #[strong(rename_to = app)]
            app,
            move |button| {
                let active = button.is_active();
                if active {
                    app.refresh_metadata_popover();
                } else {
                    app.cancel_metadata_query(false);
                }
                app.on_menu_active(active);
            }
        ));
        for button in [
            more_btn,
            tracks_btn,
            speed_btn,
            audio_btn,
            markup_copy_menu_btn,
        ] {
            button.connect_active_notify(clone!(
                #[strong(rename_to = app)]
                app,
                move |button| {
                    app.on_menu_active(button.is_active());
                }
            ));
        }
        zoom_btn.connect_active_notify(clone!(
            #[strong(rename_to = app)]
            app,
            move |button| {
                let active = button.is_active();
                if active {
                    app.update_zoom_label();
                }
                app.on_menu_active(active);
            }
        ));
        zoom_pills.fit.connect_clicked(clone!(
            #[strong(rename_to = app)]
            app,
            move |_| {
                app.execute_command(Command::ZoomFit);
            }
        ));
        zoom_pills.actual.connect_clicked(clone!(
            #[strong(rename_to = app)]
            app,
            move |_| {
                app.execute_command(Command::ZoomActual);
            }
        ));
        zoom_pills.double.connect_clicked(clone!(
            #[strong(rename_to = app)]
            app,
            move |_| {
                app.view.zoom_to(2.0, None);
            }
        ));
        zoom_scale.connect_value_changed(clone!(
            #[strong(rename_to = app)]
            app,
            move |scale| {
                if app.updating_zoom_scale.get() {
                    return;
                }
                let zoom = scale
                    .value()
                    .exp()
                    .clamp(crate::viewer::ZOOM_MIN, crate::viewer::ZOOM_MAX);
                app.zoom_value_label
                    .set_text(&format!("{:.0}%", (zoom * 100.0).round()));
                app.view.zoom_to(zoom, None);
            }
        ));
        reset_rotation_btn.connect_clicked(clone!(
            #[strong(rename_to = app)]
            app,
            move |_| {
                app.execute_command(Command::ResetRotation);
            }
        ));
        volume_scale.connect_value_changed(clone!(
            #[strong(rename_to = app)]
            app,
            move |scale| {
                if app.updating_volume_scale.get() {
                    return;
                }
                let percent = scale.value().round();
                app.volume_value_label.set_text(&format!("{percent:.0}%"));
                app.execute_command(Command::SetVolume(percent / 100.0));
            }
        ));
        app.win.connect_default_width_notify(clone!(
            #[weak]
            app,
            move |_| {
                app.fitted_for.set(None);
                app.fit_seek_bar();
            }
        ));
        let context_menu = OnceCell::new();
        let context_click = gtk::GestureClick::new();
        context_click.set_button(gdk::BUTTON_SECONDARY);
        context_click.connect_pressed(clone!(
            #[strong(rename_to = app)]
            app,
            move |gesture, _, x, y| {
                let showing_media = matches!(
                    *app.media.borrow(),
                    MediaState::Image { .. } | MediaState::Video(_)
                );
                if !showing_media || app.view.is_marking_up() {
                    return;
                }
                gesture.set_state(gtk::EventSequenceState::Claimed);
                let context_menu = context_menu.get_or_init(|| {
                    let context_menu = gtk::PopoverMenu::from_model(Some(&context_model));
                    context_menu.set_parent(&app.view);
                    context_menu.connect_visible_notify(clone!(
                        #[weak]
                        app,
                        move |menu| {
                            app.on_menu_active(menu.is_visible());
                        }
                    ));

                    context_menu
                });
                context_menu.set_pointing_to(Some(&gdk::Rectangle::new(
                    window_dimension(x, 0),
                    window_dimension(y, 0),
                    1,
                    1,
                )));
                context_menu.popup();
            }
        ));
        app.view.add_controller(context_click);

        app.win.connect_realize(clone!(
            #[weak]
            app,
            move |win| {
                let Some(toplevel) = win.surface().and_downcast::<gdk::Toplevel>() else {
                    return;
                };
                // GtkWindow installs its handler during realize. Run after it
                // so the one-time media request is not overwritten by GTK.
                toplevel.connect_compute_size(clone!(
                    #[weak]
                    app,
                    move |toplevel, size| app.compute_initial_size(toplevel, size)
                ));
            }
        ));

        // A command-line video can start before GTK maps its window. Retry
        // with the native surface once the compositor can see it.
        app.win.connect_map(clone!(
            #[weak]
            app,
            move |_| {
                if app
                    .player
                    .borrow()
                    .as_ref()
                    .is_some_and(|player| player.is_playing())
                {
                    app.start_idle_inhibition();
                }
            }
        ));

        if app.cfg.start_fullscreen {
            app.win.fullscreen();
        }

        // Clicking or dragging the seek bar seeks. Proceed — not Stop —
        // because GtkRange only moves the thumb to the pointer in its
        // default handler, which a handled signal would suppress. There is
        // no feedback loop: programmatic set_value does not fire
        // change-value.
        app.seek_bar.connect_change_value(clone!(
            #[strong(rename_to = app)]
            app,
            move |_, _, value| {
                app.with_video(|player| player.seek_fraction(value));
                glib::Propagation::Proceed
            }
        ));
        app.seek_bar.connect_value_changed(clone!(
            #[weak]
            app,
            move |_| {
                let duration = app.with_video(Player::duration).flatten().unwrap_or(0.0);
                app.update_seek_value_text(duration);
            }
        ));

        // Knowing when the pointer holds the bar keeps playback from
        // dragging the thumb back mid-scrub. GtkRange claims the pointer
        // sequence for its own drag, which would cancel a GestureClick of
        // ours — watching the raw events is what survives that.
        let press = gtk::EventControllerLegacy::new();
        press.set_propagation_phase(gtk::PropagationPhase::Capture);
        press.connect_event(clone!(
            #[strong(rename_to = app)]
            app,
            move |_, event| {
                match event.event_type() {
                    gdk::EventType::ButtonPress | gdk::EventType::TouchBegin => {
                        app.scrubbing.set(true)
                    }
                    gdk::EventType::ButtonRelease
                    | gdk::EventType::TouchEnd
                    | gdk::EventType::TouchCancel => {
                        app.scrubbing.set(false);
                        // Restart the fade-out that was held off while the
                        // bar was under the pointer.
                        app.show_chrome();
                    }
                    _ => {}
                }
                glib::Propagation::Proceed
            }
        ));
        app.seek_bar.add_controller(press);

        app.view.connect_interaction_changed(clone!(
            #[strong]
            app,
            move || app.update_cursor()
        ));
        app.view.connect_view_changed(clone!(
            #[strong]
            app,
            move |zoom_percent| {
                app.update_zoom_label();
                app.update_rotation_controls();
                if app.view.is_pannable() {
                    app.flash(&format!("{zoom_percent:.0}% · Drag or use arrows to pan"));
                } else {
                    app.flash(&format!("{zoom_percent:.0}%"));
                }
                app.update_save_enabled();
                app.schedule_svg_rerender();
            }
        ));
        app.view.connect_annotation_changed(clone!(
            #[strong]
            app,
            move |status| app.on_markup_changed(status)
        ));
        app.view.connect_navigate(clone!(
            #[strong]
            app,
            move |direction| {
                app.dispatch_action(if direction > 0 {
                    Action::Next
                } else {
                    Action::Previous
                });
            }
        ));
        // A video is on screen before the pipeline knows how big it is;
        // the size arrives with preroll (FR-6.6).
        app.view.connect_source_size(clone!(
            #[strong]
            app,
            move |size| app.size_to_media(size)
        ));
    }

    fn connect_markup_inspector_signals(self: &Rc<Self>) {
        const ALL_TOOLS: [MarkupTool; 7] = [
            MarkupTool::Select,
            MarkupTool::Box,
            MarkupTool::Arrow,
            MarkupTool::Pen,
            MarkupTool::Highlight,
            MarkupTool::Redact,
            MarkupTool::Text,
        ];
        const ALL_COLORS: [MarkupColor; 7] = [
            MarkupColor::Red,
            MarkupColor::Yellow,
            MarkupColor::Green,
            MarkupColor::Pink,
            MarkupColor::Blue,
            MarkupColor::White,
            MarkupColor::Ink,
        ];
        const ALL_REDACT_MODES: [MarkupRedactMode; 3] = [
            MarkupRedactMode::Blur,
            MarkupRedactMode::Pixel,
            MarkupRedactMode::Black,
        ];

        for (button, tool) in self.markup_tool_btns.iter().zip(ALL_TOOLS) {
            let app = self.clone();
            button.connect_toggled(move |toggle| {
                if !app.updating_markup_style.get() && toggle.is_active() {
                    app.switch_markup_tool(tool);
                }
            });
        }

        for (button, color) in self.markup_color_btns.iter().zip(ALL_COLORS) {
            let app = self.clone();
            button.connect_toggled(move |toggle| {
                if !app.updating_markup_style.get() && toggle.is_active() {
                    app.view.set_markup_color(color);
                }
            });
        }

        for (button, size) in self.markup_size_btns.iter().zip(MarkupStrokeSize::ALL) {
            let app = self.clone();
            button.connect_toggled(move |toggle| {
                if !app.updating_markup_style.get() && toggle.is_active() {
                    app.view.set_markup_stroke_size(size);
                }
            });
        }

        for (button, style) in [
            (&self.markup_box_outline_btn, MarkupBoxStyle::Outline),
            (&self.markup_box_fill_btn, MarkupBoxStyle::Fill),
        ] {
            let app = self.clone();
            button.connect_toggled(move |toggle| {
                if !app.updating_markup_style.get() && toggle.is_active() {
                    app.view.set_markup_box_style(style);
                }
            });
        }

        for (button, mode) in self.markup_redact_mode_btns.iter().zip(ALL_REDACT_MODES) {
            let app = self.clone();
            button.connect_toggled(move |toggle| {
                if !app.updating_markup_style.get() && toggle.is_active() {
                    app.view.set_markup_redact_mode(mode);
                }
            });
        }

        for (button, strength) in [
            (&self.markup_redact_soft_btn, MarkupRedactStrength::Soft),
            (&self.markup_redact_strong_btn, MarkupRedactStrength::Strong),
        ] {
            let app = self.clone();
            button.connect_toggled(move |toggle| {
                if !app.updating_markup_style.get() && toggle.is_active() {
                    app.view.set_markup_redact_strength(strength);
                }
            });
        }

        for (button, style) in [
            (&self.markup_text_pill_btn, MarkupTextStyle::Pill),
            (&self.markup_text_plain_btn, MarkupTextStyle::Plain),
        ] {
            let app = self.clone();
            button.connect_toggled(move |toggle| {
                if !app.updating_markup_style.get() && toggle.is_active() {
                    app.view.set_markup_text_style(style);
                }
            });
        }

        let app = self.clone();
        self.view.connect_text_place_requested(move |x, y, anchor| {
            app.open_text_entry(x, y, anchor);
        });

        let app = self.clone();
        self.markup_text_entry.connect_activate(move |_| {
            app.commit_text_entry();
        });

        let app = self.clone();
        self.markup_text_entry.connect_changed(move |entry| {
            if let Some(anchor) = app.markup_text_anchor.get() {
                let text = entry.text().to_string();
                let preview = if text.trim().is_empty() {
                    None
                } else {
                    Some((anchor, text))
                };
                app.view.set_markup_preview_text(preview);
            }
            app.sync_markup_copy_style();
            app.sync_action_enabled();
        });
    }

    fn setup_actions(self: &Rc<Self>, gtk_app: &gtk::Application) {
        const MANAGED_ACTIONS: &[Action] = &[
            Action::Markup,
            Action::MarkupBox,
            Action::MarkupArrow,
            Action::MarkupPen,
            Action::MarkupHighlight,
            Action::MarkupRedact,
            Action::MarkupText,
            Action::MarkupCopy,
            Action::MarkupCopyAndClose,
            Action::MarkupSaveCopy,
            Action::MarkupClear,
            Action::Save,
            Action::Undo,
        ];
        for (name, _) in Action::CONFIGURABLE {
            if MANAGED_ACTIONS.contains(name) {
                continue;
            }
            let action = gio::SimpleAction::new(name.name(), None);
            let app = self.clone();
            let name = *name;
            action.connect_activate(move |_, _| app.dispatch_action(name));
            self.win.add_action(&action);
        }

        let app = self.clone();
        self.markup_action
            .connect_activate(move |_, _| app.dispatch_action(Action::Markup));
        self.win.add_action(&self.markup_action);

        let app = self.clone();
        self.markup_box_action.connect_activate(move |_, _| {
            app.dispatch_action(Action::MarkupBox);
        });
        self.win.add_action(&self.markup_box_action);

        let app = self.clone();
        self.markup_arrow_action.connect_activate(move |_, _| {
            app.dispatch_action(Action::MarkupArrow);
        });
        self.win.add_action(&self.markup_arrow_action);

        let app = self.clone();
        self.markup_pen_action.connect_activate(move |_, _| {
            app.dispatch_action(Action::MarkupPen);
        });
        self.win.add_action(&self.markup_pen_action);

        let app = self.clone();
        self.markup_highlight_action.connect_activate(move |_, _| {
            app.dispatch_action(Action::MarkupHighlight);
        });
        self.win.add_action(&self.markup_highlight_action);

        let app = self.clone();
        self.markup_redact_action.connect_activate(move |_, _| {
            app.dispatch_action(Action::MarkupRedact);
        });
        self.win.add_action(&self.markup_redact_action);

        let app = self.clone();
        self.markup_text_action.connect_activate(move |_, _| {
            app.dispatch_action(Action::MarkupText);
        });
        self.win.add_action(&self.markup_text_action);

        let app = self.clone();
        self.markup_copy_action
            .connect_activate(move |_, _| app.dispatch_action(Action::MarkupCopy));
        self.win.add_action(&self.markup_copy_action);

        let app = self.clone();
        self.markup_copy_close_action
            .connect_activate(move |_, _| app.dispatch_action(Action::MarkupCopyAndClose));
        self.win.add_action(&self.markup_copy_close_action);

        let app = self.clone();
        self.markup_save_copy_action
            .connect_activate(move |_, _| app.dispatch_action(Action::MarkupSaveCopy));
        self.win.add_action(&self.markup_save_copy_action);

        let app = self.clone();
        self.markup_clear_action.connect_activate(move |_, _| {
            app.dispatch_action(Action::MarkupClear);
        });
        self.win.add_action(&self.markup_clear_action);

        let app = self.clone();
        self.save_action.set_enabled(false);
        self.save_action
            .connect_activate(move |_, _| app.dispatch_action(Action::Save));
        self.win.add_action(&self.save_action);

        let app = self.clone();
        self.undo_action.set_enabled(false);
        self.undo_action.connect_activate(move |_, _| {
            app.dispatch_action(Action::Undo);
        });
        self.win.add_action(&self.undo_action);

        let app = self.clone();
        self.subtitle_action.connect_activate(move |_, parameter| {
            let Some(target) = parameter.and_then(glib::Variant::str) else {
                return;
            };
            let choice = match target {
                "auto" => SubtitleChoice::Automatic,
                "off" => SubtitleChoice::Off,
                target => {
                    let Some(id) = target.strip_prefix("track:") else {
                        return;
                    };
                    SubtitleChoice::Track(id.to_string())
                }
            };
            app.dispatch_subtitle(choice);
        });
        self.win.add_action(&self.subtitle_action);

        let app = self.clone();
        self.audio_action.connect_activate(move |_, parameter| {
            let Some(target) = parameter.and_then(glib::Variant::str) else {
                return;
            };
            let choice = match target {
                "auto" => AudioChoice::Automatic,
                target => {
                    let Some(id) = target.strip_prefix("track:") else {
                        return;
                    };
                    AudioChoice::Track(id.to_string())
                }
            };
            app.dispatch_audio(choice);
        });
        self.win.add_action(&self.audio_action);

        let app = self.clone();
        self.speed_action.connect_activate(move |_, parameter| {
            let Some(rate) = parameter.and_then(glib::Variant::get::<f64>) else {
                return;
            };
            app.dispatch_speed(rate);
        });
        self.win.add_action(&self.speed_action);

        // Defaults merged with user binds (FR-8.2); a user bind takes
        // the key over from the default action.
        let mut key_to_action: BTreeMap<&str, Action> = Action::DEFAULT_BINDS
            .iter()
            .map(|(key, action)| (*key, *action))
            .collect();
        for (key, action) in &self.cfg.binds {
            if gtk::accelerator_parse(key).is_none() {
                eprintln!("kina: config: cannot parse key `{key}`");
                continue;
            }
            // `bind=<key> none` takes a key away without replacing it —
            // otherwise a default binding can only ever be overridden.
            if action == "none" {
                key_to_action.remove(key.as_str());
                continue;
            }
            let Some(action) = Action::parse(action) else {
                eprintln!("kina: config: unknown action `{action}` for bind `{key}`");
                continue;
            };
            key_to_action.insert(key.as_str(), action);
        }
        let mut action_to_keys: BTreeMap<Action, Vec<&str>> = BTreeMap::new();
        for (key, action) in &key_to_action {
            action_to_keys.entry(*action).or_default().push(key);
        }
        for (action, keys) in &action_to_keys {
            gtk_app.set_accels_for_action(&action.detailed_name(), keys);
        }
        self.update_control_mode();
    }

    pub(super) fn help_scroll(&self) -> &gtk::ScrolledWindow {
        self.help.get_or_init(|| {
            // Keybinding cheat sheet (NFR-5.2).
            let help_label = gtk::Label::new(None);
            help_label.set_wrap(true);
            help_label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            help_label.set_max_width_chars(74);
            let help_scroll = gtk::ScrolledWindow::builder()
                .child(&help_label)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vscrollbar_policy(gtk::PolicyType::Automatic)
                .propagate_natural_width(true)
                .propagate_natural_height(true)
                .max_content_width(760)
                .max_content_height(600)
                .halign(gtk::Align::Center)
                .valign(gtk::Align::Center)
                .margin_start(12)
                .margin_end(12)
                .margin_top(12)
                .margin_bottom(12)
                .visible(false)
                .build();
            help_scroll.add_css_class("help");
            help_scroll.set_accessible_role(gtk::AccessibleRole::Group);
            help_scroll.update_property(&[gtk::accessible::Property::Label("Keyboard shortcuts")]);
            self.overlay.add_overlay(&help_scroll);

            let gtk_app = self
                .win
                .application()
                .expect("Kina windows belong to an application");
            help_label.set_markup(&Self::build_help(&gtk_app));
            help_scroll
        })
    }

    fn build_help(gtk_app: &gtk::Application) -> String {
        let mut rows: Vec<(String, &str)> = Vec::new();
        for (action, description) in Action::CONFIGURABLE {
            if description.is_empty() {
                continue;
            }
            let accels = gtk_app.accels_for_action(&action.detailed_name());
            if accels.is_empty() {
                continue;
            }
            // "<Control>z" is the binding syntax, not something to read;
            // GTK renders it the way the rest of the desktop writes it.
            let keys: Vec<String> = accels
                .iter()
                .map(|accel| match gtk::accelerator_parse(accel) {
                    Some((key, mods)) => gtk::accelerator_get_label(key, mods).to_string(),
                    None => accel.to_string(),
                })
                .collect();
            rows.push((keys.join(", "), description));
        }
        let width = rows
            .iter()
            .map(|(keys, _)| keys.chars().count())
            .max()
            .unwrap_or(0);
        let mut lines = Vec::with_capacity(rows.len() + 8);
        lines.push("<b>Keys</b>".to_string());
        lines.push(String::new());
        lines.extend(
            rows.iter()
                .map(|(keys, description)| help_line(keys, description, width)),
        );
        lines.push(String::new());
        lines.push(
            "<tt>Escape</tt> cancels Quick Markup, leaves fullscreen, then closes".to_string(),
        );
        lines.push("Scroll: zoom · horizontal scroll: navigate".to_string());
        lines.push("Left-drag: pan (zoomed) · middle-drag: move window".to_string());
        lines.push("Middle-click: fit/actual size · double-click: fullscreen".to_string());
        lines.push("Drag an edge or corner: resize the window".to_string());
        lines.join("\n")
    }

    /// Give native controls and help priority before adapting Viewer input.
    fn setup_controllers(self: &Rc<Self>) {
        // Run before application accelerators: native control keys belong
        // to the focused widget, and help's navigation must never change media.
        let control_keys = gtk::EventControllerKey::new();
        control_keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        control_keys.connect_key_pressed(clone!(
            #[weak(rename_to = app)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |controller, key, keycode, mods| {
                if app.help_visible() {
                    return app.handle_help_key(key, mods);
                }
                if WidgetExt::is_visible(&app.markup_text_entry) {
                    if key == gdk::Key::Escape {
                        app.cancel_text_entry();
                        return glib::Propagation::Stop;
                    }
                    if matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
                        app.commit_text_entry();
                        return glib::Propagation::Stop;
                    }
                    // Forward to the actual focused internal GtkText widget rather than
                    // the outer GtkEntry wrapper, and never fall through to markup shortcuts.
                    let target = RootExt::focus(&app.win)
                        .filter(|widget| {
                            widget == app.markup_text_entry.upcast_ref::<gtk::Widget>()
                                || widget.is_ancestor(&app.markup_text_entry)
                        })
                        .unwrap_or_else(|| app.markup_text_entry.clone().upcast());
                    if controller.forward(&target) {
                        app.forwarded_key_targets
                            .borrow_mut()
                            .insert(keycode, target.downgrade());
                    }
                    return glib::Propagation::Stop;
                }
                let plain_key = !mods.intersects(
                    gdk::ModifierType::CONTROL_MASK
                        | gdk::ModifierType::ALT_MASK
                        | gdk::ModifierType::SUPER_MASK
                        | gdk::ModifierType::SHIFT_MASK,
                );
                if app.view.is_marking_up() && plain_key {
                    let normalized = key.to_lower();
                    let is_user_bound = app.cfg.binds.keys().any(|accel| {
                        gtk::accelerator_parse(accel).is_some_and(|(parsed_key, parsed_mods)| {
                            parsed_key.to_lower() == normalized
                                && parsed_mods == gdk::ModifierType::empty()
                        })
                    });
                    if !is_user_bound {
                        match normalized {
                            gdk::Key::v => {
                                app.switch_markup_tool(MarkupTool::Select);
                                return glib::Propagation::Stop;
                            }
                            gdk::Key::Delete | gdk::Key::KP_Delete | gdk::Key::BackSpace => {
                                if app.view.delete_selected_markup() {
                                    return glib::Propagation::Stop;
                                }
                            }
                            gdk::Key::r => {
                                app.switch_markup_tool(MarkupTool::Redact);
                                return glib::Propagation::Stop;
                            }
                            gdk::Key::bracketleft => {
                                app.view.step_markup_stroke_size(-1);
                                return glib::Propagation::Stop;
                            }
                            gdk::Key::bracketright => {
                                app.view.step_markup_stroke_size(1);
                                return glib::Propagation::Stop;
                            }
                            gdk::Key::_1 => {
                                app.view.set_markup_palette_index(0);
                                return glib::Propagation::Stop;
                            }
                            gdk::Key::_2 => {
                                app.view.set_markup_palette_index(1);
                                return glib::Propagation::Stop;
                            }
                            gdk::Key::_3 => {
                                app.view.set_markup_palette_index(2);
                                return glib::Propagation::Stop;
                            }
                            gdk::Key::_4 => {
                                app.view.set_markup_palette_index(3);
                                return glib::Propagation::Stop;
                            }
                            gdk::Key::_5 => {
                                app.view.set_markup_palette_index(4);
                                return glib::Propagation::Stop;
                            }
                            _ => {}
                        }
                    }
                }
                if !matches!(key, gdk::Key::Tab | gdk::Key::ISO_Left_Tab)
                    && app.forwarded_key_targets.borrow().len() < MAX_FORWARDED_KEYS
                    && (app.chrome.iter().any(|w| app.focus_is_inside(w))
                        || app.focus_is_inside(&app.status_area)
                        || app.focus_is_inside(&app.toast_revealer))
                {
                    let mut widget = RootExt::focus(&app.win);
                    while let Some(current) = widget {
                        if current == *app.win.upcast_ref::<gtk::Widget>() {
                            break;
                        }
                        if controller.forward(&current) {
                            app.forwarded_key_targets
                                .borrow_mut()
                                .insert(keycode, current.downgrade());
                            return glib::Propagation::Stop;
                        }
                        widget = current.parent();
                    }
                }
                glib::Propagation::Proceed
            }
        ));
        // The window controller consumes matching releases after a handled
        // press. Complete the pair at its original recipient, even if the
        // action moved focus. Weak references do not retain retired widgets.
        control_keys.connect_key_released(clone!(
            #[weak(rename_to = app)]
            self,
            move |controller, _, keycode, _| {
                let target = app.forwarded_key_targets.borrow_mut().remove(&keycode);
                if let Some(target) = target.and_then(|target| target.upgrade()) {
                    controller.forward(&target);
                }
            }
        ));
        self.win.add_controller(control_keys);
        self.win.connect_focus_widget_notify(clone!(
            #[weak(rename_to = app)]
            self,
            move |_| app.show_chrome()
        ));

        // Mouse movement and keyboard focus reveal the chrome (FR-6.2).
        let motion = gtk::EventControllerMotion::new();
        // Keep pointer position and idle feedback current even after a child
        // gesture claims panning or drawing and stops bubble propagation.
        motion.set_propagation_phase(gtk::PropagationPhase::Capture);
        motion.connect_motion(clone!(
            #[strong(rename_to = app)]
            self,
            move |_, x, y| {
                app.pointer.set((x, y));
                app.show_chrome();
                app.update_cursor();
            }
        ));
        motion.connect_leave(clone!(
            #[strong(rename_to = app)]
            self,
            move |_| {
                // Order matters: hide_chrome re-decides the cursor from
                // the last known position, so the reset goes after it.
                app.hide_chrome();
                if !app.view.is_panning() {
                    app.win.set_cursor_from_name(None);
                }
            }
        ));
        self.win.add_controller(motion);

        // A frameless window has no decorations to grab, so the edges are
        // the app's job (FR-6.4). Capture phase, and claiming only inside
        // the margin, puts the edge ahead of the pan and window-move
        // drags that start on the image while leaving them untouched
        // everywhere else.
        let resize = gtk::GestureDrag::new();
        resize.set_propagation_phase(gtk::PropagationPhase::Capture);
        resize.connect_drag_begin(clone!(
            #[strong(rename_to = app)]
            self,
            move |gesture, x, y| {
                let Some(edge) = app.resize_edge(x, y) else {
                    return;
                };
                let Some(surface) = app.win.surface() else {
                    return;
                };
                let Ok(toplevel) = surface.downcast::<gdk::Toplevel>() else {
                    return;
                };
                let Some(device) = gesture.device() else {
                    return;
                };
                gesture.set_state(gtk::EventSequenceState::Claimed);
                // The compositor owns the drag from here (Wayland has no
                // client-side window geometry).
                toplevel.begin_resize(
                    edge,
                    Some(&device),
                    i32::try_from(gdk::BUTTON_PRIMARY).unwrap_or(1),
                    x,
                    y,
                    gesture.current_event_time(),
                );
            }
        ));
        self.win.add_controller(resize);

        // A pointer parked on the controls generates no motion, so the
        // fade timer would run out under it and take the click target
        // away. Hovering holds them until the pointer moves off.
        for w in &self.chrome {
            let hover = gtk::EventControllerMotion::new();
            hover.connect_enter(clone!(
                #[strong(rename_to = app)]
                self,
                move |_, _, _| {
                    app.pointer_on_chrome.set(true);
                    app.update_cursor();
                }
            ));
            hover.connect_leave(clone!(
                #[strong(rename_to = app)]
                self,
                move |_| {
                    app.pointer_on_chrome.set(false);
                    app.show_chrome();
                    app.update_cursor();
                }
            ));
            w.add_controller(hover);
        }
        // The status actions do not fade with media chrome, but resting the
        // pointer on one must still keep the cursor visible until it leaves.
        let status_hover = gtk::EventControllerMotion::new();
        status_hover.connect_enter(clone!(
            #[strong(rename_to = app)]
            self,
            move |_, _, _| app.pointer_on_status.set(true)
        ));
        status_hover.connect_leave(clone!(
            #[strong(rename_to = app)]
            self,
            move |_| {
                app.pointer_on_status.set(false);
                app.show_chrome();
            }
        ));
        self.status_area.add_controller(status_hover);

        // Double-click: fullscreen. Middle-click: fit/100% toggle (FR-4.3).
        let click = gtk::GestureClick::new();
        click.set_button(gdk::BUTTON_PRIMARY);
        click.connect_pressed(clone!(
            #[strong(rename_to = app)]
            self,
            move |_, n_press, _, _| {
                if n_press == 2 {
                    WidgetExt::activate_action(&app.win, &Action::Fullscreen.detailed_name(), None)
                        .ok();
                }
            }
        ));
        self.win.add_controller(click);
        let middle = gtk::GestureClick::new();
        middle.set_button(gdk::BUTTON_MIDDLE);
        // Toggle only on release: a middle drag must leave the zoom alone.
        middle.connect_released(clone!(
            #[strong(rename_to = app)]
            self,
            move |_, _, _, _| app.view.toggle_fit_actual()
        ));
        self.win.add_controller(middle);

        // Middle-button canvas drag moves the window at any zoom, including
        // during Quick Markup. Primary drag remains owned by the Viewer.
        let drag = gtk::GestureDrag::new();
        drag.set_button(gdk::BUTTON_MIDDLE);
        let began = Rc::new(Cell::new(false));
        drag.connect_drag_begin(clone!(
            #[strong]
            began,
            move |_, _, _| began.set(false)
        ));
        drag.connect_drag_update(clone!(
            #[strong(rename_to = app)]
            self,
            #[strong]
            began,
            move |gesture, dx, dy| {
                if began.get() || dx.hypot(dy) < crate::viewer::DRAG_THRESHOLD {
                    return;
                }
                // Claim before attempting the compositor handoff, so release
                // cannot toggle zoom even when moving is unavailable.
                began.set(true);
                gesture.set_state(gtk::EventSequenceState::Claimed);
                if app.win.is_fullscreen() {
                    return;
                }
                let Some(surface) = app.win.surface() else {
                    return;
                };
                let Ok(toplevel) = surface.downcast::<gdk::Toplevel>() else {
                    return;
                };
                let Some(device) = gesture.device() else {
                    return;
                };
                let (start_x, start_y) = gesture.start_point().unwrap_or((0.0, 0.0));
                toplevel.begin_move(
                    &device,
                    i32::try_from(gdk::BUTTON_MIDDLE).unwrap_or(2),
                    start_x,
                    start_y,
                    gesture.current_event_time(),
                );
            }
        ));
        self.win.add_controller(drag);

        // Nautilus sends `GdkFileList`, even for one file. Accept that
        // native payload for real Files drags; keep GioFile as a fallback
        // for sources that advertise only a single file (FR-1.5/10.7).
        let file_list_drop =
            gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        file_list_drop.connect_drop(clone!(
            #[strong(rename_to = app)]
            self,
            move |_, value, _, _| {
                if let Ok(files) = value.get::<gdk::FileList>() {
                    return app.handle_dropped_files(files.files());
                }
                false
            }
        ));
        self.win.add_controller(file_list_drop);

        let single_file_drop =
            gtk::DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
        single_file_drop.connect_drop(clone!(
            #[strong(rename_to = app)]
            self,
            move |_, value, _, _| value
                .get::<gio::File>()
                .is_ok_and(|file| app.handle_dropped_files(vec![file]))
        ));
        self.win.add_controller(single_file_drop);
    }
}

/// Empty / error state (FR-1.4/1.5). Real buttons give both choices distinct
/// accessible names and normal keyboard focus.
fn build_status_area() -> (gtk::Box, gtk::Label, gtk::Label) {
    let status = gtk::Label::new(Some("Open a file or folder…"));
    status.set_wrap(true);
    status.set_justify(gtk::Justification::Center);
    status.set_accessible_role(gtk::AccessibleRole::Status);
    status.add_css_class("status");
    let status_hint = gtk::Label::new(Some("Or drag and drop a photo or video here"));
    status_hint.set_wrap(true);
    status_hint.set_justify(gtk::Justification::Center);
    status_hint.add_css_class("status-hint");
    let open_file_btn = gtk::Button::with_label("Open File…");
    open_file_btn.set_action_name(Some(&Action::OpenFile.detailed_name()));
    let open_folder_btn = gtk::Button::with_label("Open Folder…");
    open_folder_btn.set_action_name(Some(&Action::OpenFolder.detailed_name()));
    let status_actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    status_actions.set_halign(gtk::Align::Center);
    status_actions.add_css_class("status-actions");
    status_actions.append(&open_file_btn);
    status_actions.append(&open_folder_btn);
    let status_area = gtk::Box::new(gtk::Orientation::Vertical, 12);
    status_area.set_halign(gtk::Align::Center);
    status_area.set_valign(gtk::Align::Center);
    status_area.set_margin_start(16);
    status_area.set_margin_end(16);
    status_area.append(&status);
    status_area.append(&status_hint);
    status_area.append(&status_actions);
    (status_area, status, status_hint)
}

/// Top-left clickable pill showing filename, position, and local metadata popover.
fn build_info_bar() -> (
    gtk::MenuButton,
    gtk::Separator,
    gtk::Label,
    gtk::Label,
    gtk::Box,
) {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let name_label = gtk::Label::new(None);
    name_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    name_label.set_max_width_chars(28);
    content.append(&name_label);
    let info_separator = gtk::Separator::new(gtk::Orientation::Vertical);
    content.append(&info_separator);
    let pos_label = gtk::Label::new(None);
    pos_label.add_css_class("position");
    content.append(&pos_label);

    let metadata_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let popover = gtk::Popover::builder()
        .child(&metadata_box)
        .autohide(true)
        .build();
    popover.add_css_class("osd-popover");
    popover.add_css_class("metadata-popover");

    let info_bar = gtk::MenuButton::builder()
        .child(&content)
        .popover(&popover)
        .tooltip_text("File details")
        .build();
    info_bar.add_css_class("info-bar");
    info_bar.set_halign(gtk::Align::Start);
    info_bar.set_valign(gtk::Align::Start);
    info_bar.set_visible(false);
    (
        info_bar,
        info_separator,
        name_label,
        pos_label,
        metadata_box,
    )
}

fn defer_menu(button: &gtk::MenuButton, menu: &gio::Menu) {
    let menu = menu.clone();
    button.set_create_popup_func(move |button| {
        if button.popover().is_none() {
            button.set_menu_model(Some(&menu));
        }
    });
}

/// Top-right controls: More, separator, fullscreen, close across all media types.
fn build_window_controls(more_btn: &gtk::MenuButton) -> gtk::Box {
    let window_controls = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    window_controls.add_css_class("osd-surface");
    window_controls.add_css_class("window-controls");
    window_controls.set_halign(gtk::Align::End);
    window_controls.set_valign(gtk::Align::Start);
    window_controls.append(more_btn);
    window_controls.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    let fullscreen_btn = bar_button(
        "kina-view-fullscreen-symbolic",
        &Action::Fullscreen.detailed_name(),
        "Fullscreen",
    );
    window_controls.append(&fullscreen_btn);
    let close_btn = bar_button(
        "kina-window-close-symbolic",
        &Action::Close.detailed_name(),
        "Close",
    );
    window_controls.append(&close_btn);
    window_controls
}

fn build_osd_popover(child: &impl IsA<gtk::Widget>) -> gtk::Popover {
    let popover = gtk::Popover::builder().child(child).autohide(true).build();
    popover.add_css_class("osd-popover");
    popover.add_css_class("audio-popover");
    popover
}

struct SpeedControls {
    button: gtk::MenuButton,
    label: gtk::Label,
    pills: Vec<(f64, gtk::Button)>,
}

fn build_speed_button() -> SpeedControls {
    // Live rate readout shown in the video bar.
    let label = gtk::Label::new(Some("1×"));
    label.add_css_class("numeric");
    label.set_halign(gtk::Align::Center);
    label.set_valign(gtk::Align::Center);

    // Compact preset pill strip inside the popover.
    let speed_icon = gtk::Image::from_icon_name("kina-playback-speed-symbolic");
    speed_icon.add_css_class("popover-leading-icon");
    speed_icon.set_halign(gtk::Align::Center);
    speed_icon.set_valign(gtk::Align::Center);
    let pill_strip = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    pill_strip.set_hexpand(true);
    pill_strip.set_homogeneous(true);
    pill_strip.add_css_class("speed-pills");
    let mut pills = Vec::with_capacity(PLAYBACK_RATES.len());
    for rate in PLAYBACK_RATES {
        let pill = gtk::Button::with_label(&format_speed_pill(*rate));
        pill.set_action_name(Some(&Action::SpeedSet.detailed_name()));
        pill.set_action_target_value(Some(&rate.to_variant()));
        pill.set_tooltip_text(Some(&format_playback_rate(*rate)));
        pill.add_css_class("flat");
        pill.add_css_class("speed-pill");
        if (*rate - 1.0).abs() < f64::EPSILON {
            pill.add_css_class("active");
        }
        pill_strip.append(&pill);
        pills.push((*rate, pill));
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_valign(gtk::Align::Center);
    row.append(&speed_icon);
    row.append(&pill_strip);

    // Assemble popover and menu button.
    let popover = build_osd_popover(&row);
    let button = gtk::MenuButton::builder()
        .child(&label)
        .popover(&popover)
        .tooltip_text("Playback speed")
        .build();
    button.set_direction(gtk::ArrowType::Up);
    button.set_always_show_arrow(false);
    button.add_css_class("flat");
    button.add_css_class("text-control");
    SpeedControls {
        button,
        label,
        pills,
    }
}

struct AudioControls {
    button: gtk::MenuButton,
    icon: gtk::Image,
    mute_btn: gtk::Button,
    volume_scale: gtk::Scale,
    volume_value_label: gtk::Label,
}

fn build_audio_button() -> AudioControls {
    // Speaker icon shown in the video bar.
    let icon = gtk::Image::from_icon_name("kina-audio-volume-high-symbolic");
    icon.set_halign(gtk::Align::Center);
    icon.set_valign(gtk::Align::Center);

    // Mute toggle, volume slider, and percentage readout.
    let mute_btn = bar_button(
        "kina-audio-volume-high-symbolic",
        &Action::Mute.detailed_name(),
        "Mute (M)",
    );
    mute_btn.add_css_class("popover-icon-btn");

    let volume_scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 150.0, 1.0);
    volume_scale.set_hexpand(true);
    volume_scale.set_size_request(148, -1);
    volume_scale.set_draw_value(false);
    volume_scale.set_value(100.0);
    volume_scale.add_css_class("kina-slider");
    volume_scale.update_property(&[gtk::accessible::Property::Label("Volume")]);
    let volume_value_label = gtk::Label::new(Some("100%"));
    volume_value_label.set_width_chars(4);
    volume_value_label.set_halign(gtk::Align::End);
    volume_value_label.add_css_class("dim");
    volume_value_label.add_css_class("numeric");
    let sound_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    sound_row.set_valign(gtk::Align::Center);
    sound_row.append(&mute_btn);
    sound_row.append(&volume_scale);
    sound_row.append(&volume_value_label);

    // Assemble popover and menu button.
    let popover = build_osd_popover(&sound_row);
    let button = gtk::MenuButton::builder()
        .child(&icon)
        .popover(&popover)
        .tooltip_text("Sound and volume")
        .build();
    button.set_direction(gtk::ArrowType::Up);
    button.set_always_show_arrow(false);
    button.add_css_class("flat");
    AudioControls {
        button,
        icon,
        mute_btn,
        volume_scale,
        volume_value_label,
    }
}

#[derive(Clone)]
pub(super) struct ZoomPills {
    pub(super) fit: gtk::Button,
    pub(super) actual: gtk::Button,
    pub(super) double: gtk::Button,
}

struct ZoomControls {
    button: gtk::MenuButton,
    label: gtk::Label,
    scale: gtk::Scale,
    value_label: gtk::Label,
    pills: ZoomPills,
}

fn build_zoom_button() -> ZoomControls {
    // Loupe icon paired with the current zoom mode or percentage in the photo bar.
    let icon = gtk::Image::from_icon_name("kina-zoom-symbolic");
    let zoom_label = gtk::Label::new(Some("Fit"));
    zoom_label.add_css_class("numeric");
    let bar_content = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    bar_content.append(&icon);
    bar_content.append(&zoom_label);

    // Preset pills for common zoom targets.
    let pill_strip = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    pill_strip.set_homogeneous(true);
    pill_strip.add_css_class("speed-pills");
    let fit = gtk::Button::with_label("Fit");
    let actual = gtk::Button::with_label("100%");
    let double = gtk::Button::with_label("200%");
    for pill in [&fit, &actual, &double] {
        pill.add_css_class("flat");
        pill.add_css_class("speed-pill");
        pill_strip.append(pill);
    }
    fit.add_css_class("active");

    // Logarithmic slider spanning the full viewer range (ZOOM_MIN..=ZOOM_MAX)
    // so precision stays comfortable around 50–200%.
    let slider_icon = gtk::Image::from_icon_name("kina-zoom-symbolic");
    slider_icon.add_css_class("popover-leading-icon");
    let zoom_scale = gtk::Scale::with_range(
        gtk::Orientation::Horizontal,
        crate::viewer::ZOOM_MIN.ln(),
        crate::viewer::ZOOM_MAX.ln(),
        0.01,
    );
    zoom_scale.set_hexpand(true);
    zoom_scale.set_size_request(148, -1);
    zoom_scale.set_draw_value(false);
    zoom_scale.set_value(1.0_f64.ln());
    zoom_scale.add_css_class("kina-slider");
    zoom_scale.update_property(&[gtk::accessible::Property::Label("Zoom")]);
    let zoom_value_label = gtk::Label::new(Some("100%"));
    zoom_value_label.set_width_chars(5);
    zoom_value_label.set_halign(gtk::Align::End);
    zoom_value_label.add_css_class("dim");
    zoom_value_label.add_css_class("numeric");
    let slider_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    slider_row.append(&slider_icon);
    slider_row.append(&zoom_scale);
    slider_row.append(&zoom_value_label);

    // Assemble popover and menu button.
    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    body.append(&pill_strip);
    body.append(&slider_row);

    let popover = build_osd_popover(&body);
    let button = gtk::MenuButton::builder()
        .child(&bar_content)
        .popover(&popover)
        .tooltip_text("Zoom level")
        .build();
    button.set_direction(gtk::ArrowType::Up);
    button.set_always_show_arrow(false);
    button.add_css_class("flat");
    button.add_css_class("text-control");
    ZoomControls {
        button,
        label: zoom_label,
        scale: zoom_scale,
        value_label: zoom_value_label,
        pills: ZoomPills {
            fit,
            actual,
            double,
        },
    }
}

struct PhotoControls {
    container: gtk::Box,
    animation_btn: gtk::Button,
    animation_separator: gtk::Separator,
    zoom_btn: gtk::MenuButton,
    zoom_label: gtk::Label,
    zoom_scale: gtk::Scale,
    zoom_value_label: gtk::Label,
    zoom_pills: ZoomPills,
    rotate_ccw_btn: gtk::Button,
    rotation_revealer: gtk::Revealer,
    rotation_controls: gtk::Box,
    rotation_controls_separator: gtk::Separator,
    rotation_status_label: gtk::Label,
    reset_rotation_btn: gtk::Button,
    markup_separator: gtk::Separator,
    markup_btn: gtk::Button,
    save_btn: gtk::Button,
}

fn build_photo_controls() -> PhotoControls {
    let container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    container.set_halign(gtk::Align::Center);
    let main_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    main_row.set_halign(gtk::Align::Center);
    let animation_btn = bar_button(
        "kina-media-playback-pause-symbolic",
        &Action::PlayPause.detailed_name(),
        "Pause animation",
    );
    animation_btn.set_visible(false);
    let animation_separator = gtk::Separator::new(gtk::Orientation::Vertical);
    animation_separator.set_visible(false);
    main_row.append(&animation_btn);
    main_row.append(&animation_separator);

    let zoom = build_zoom_button();
    main_row.append(&zoom.button);

    main_row.append(&gtk::Separator::new(gtk::Orientation::Vertical));

    let rotate_ccw_btn = bar_button(
        "kina-object-rotate-left-symbolic",
        &Action::RotateCounterclockwise.detailed_name(),
        "Rotate left (Shift+R)",
    );
    let rotate_cw_btn = bar_button(
        "kina-object-rotate-right-symbolic",
        &Action::RotateClockwise.detailed_name(),
        "Rotate right (R)",
    );
    main_row.append(&rotate_ccw_btn);
    main_row.append(&rotate_cw_btn);

    let rotation_controls = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    rotation_controls.set_halign(gtk::Align::Center);
    let rotation_controls_separator = gtk::Separator::new(gtk::Orientation::Vertical);
    rotation_controls.append(&rotation_controls_separator);
    let rotation_status_label = gtk::Label::new(None);
    rotation_status_label.set_accessible_role(gtk::AccessibleRole::Status);
    rotation_status_label.add_css_class("rotation-status");
    rotation_controls.append(&rotation_status_label);
    let reset_rotation_btn = gtk::Button::from_icon_name("kina-edit-undo-symbolic");
    reset_rotation_btn.set_tooltip_text(Some("Reset pending view rotation"));
    reset_rotation_btn.add_css_class("flat");
    rotation_controls.append(&reset_rotation_btn);
    let save_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    save_box.append(&gtk::Image::from_icon_name("kina-document-save-symbolic"));
    save_box.append(&gtk::Label::new(Some("Save")));
    let save_btn = gtk::Button::builder()
        .child(&save_box)
        .tooltip_text("Save rotation to file (S)")
        .build();
    save_btn.set_action_name(Some(&Action::Save.detailed_name()));
    save_btn.add_css_class("flat");
    save_btn.add_css_class("text-control");
    save_btn.add_css_class("accent-action");
    save_btn.set_visible(false);
    rotation_controls.append(&save_btn);
    let rotation_revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideRight)
        .transition_duration(280)
        .reveal_child(false)
        .child(&rotation_controls)
        .build();

    let markup_separator = gtk::Separator::new(gtk::Orientation::Vertical);
    main_row.append(&markup_separator);

    let markup_btn = bar_button(
        "kina-document-edit-symbolic",
        &Action::Markup.detailed_name(),
        "Quick Markup (A)",
    );
    markup_btn.update_property(&[gtk::accessible::Property::Label("Quick Markup")]);
    main_row.append(&markup_btn);

    container.append(&main_row);
    container.append(&rotation_revealer);
    container.set_visible(false);
    PhotoControls {
        container,
        animation_btn,
        animation_separator,
        zoom_btn: zoom.button,
        zoom_label: zoom.label,
        zoom_scale: zoom.scale,
        zoom_value_label: zoom.value_label,
        zoom_pills: zoom.pills,
        rotate_ccw_btn,
        rotation_revealer,
        rotation_controls,
        rotation_controls_separator,
        rotation_status_label,
        reset_rotation_btn,
        markup_separator,
        markup_btn,
        save_btn,
    }
}

struct MarkupInspector {
    revealer: gtk::Revealer,
    tool_label: gtk::Label,
    swatch_row: gtk::Box,
    swatch_sep: gtk::Separator,
    color_btns: [gtk::ToggleButton; 7],
    size_box: gtk::Box,
    size_btns: [gtk::ToggleButton; 3],
    box_style_sep: gtk::Separator,
    box_style_box: gtk::Box,
    box_outline_btn: gtk::ToggleButton,
    box_fill_btn: gtk::ToggleButton,
    redact_mode_box: gtk::Box,
    redact_mode_btns: [gtk::ToggleButton; 3],
    redact_str_sep: gtk::Separator,
    redact_str_box: gtk::Box,
    redact_soft_btn: gtk::ToggleButton,
    redact_strong_btn: gtk::ToggleButton,
    text_style_sep: gtk::Separator,
    text_style_box: gtk::Box,
    text_pill_btn: gtk::ToggleButton,
    text_plain_btn: gtk::ToggleButton,
}

struct MarkupControls {
    controls: gtk::Box,
    separator: gtk::Separator,
    tool_btns: [gtk::ToggleButton; 7],
    copy_split: gtk::Box,
    copy_label: gtk::Label,
    copy_menu_btn: gtk::MenuButton,
}

fn build_markup_status_cue() -> (gtk::Revealer, gtk::Label, gtk::Label) {
    let cue_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    cue_box.add_css_class("osd-surface");
    cue_box.add_css_class("markup-hint");
    cue_box.set_halign(gtk::Align::Center);

    let live_dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    live_dot.add_css_class("markup-live-dot");
    live_dot.set_valign(gtk::Align::Center);
    live_dot.set_size_request(6, 6);

    let markup_status_label = gtk::Label::new(Some("Original unchanged"));
    let sep = gtk::Label::new(Some("·"));
    sep.add_css_class("dim");
    let markup_shortcut_label =
        gtk::Label::new(Some("1–5 color · [ / ] stroke · Ctrl+Z undo · Ctrl+C copy"));
    markup_shortcut_label.add_css_class("dim");

    cue_box.append(&live_dot);
    cue_box.append(&markup_status_label);
    cue_box.append(&sep);
    cue_box.append(&markup_shortcut_label);

    let revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideUp)
        .transition_duration(220)
        .reveal_child(false)
        .halign(gtk::Align::Center)
        .child(&cue_box)
        .build();
    (revealer, markup_status_label, markup_shortcut_label)
}

fn build_markup_inspector() -> MarkupInspector {
    const ALL_COLORS: [MarkupColor; 7] = [
        MarkupColor::Red,
        MarkupColor::Yellow,
        MarkupColor::Green,
        MarkupColor::Pink,
        MarkupColor::Blue,
        MarkupColor::White,
        MarkupColor::Ink,
    ];

    let shelf = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    shelf.add_css_class("osd-surface");
    shelf.add_css_class("markup-inspector");
    shelf.set_halign(gtk::Align::Center);

    let tool_label = gtk::Label::new(None);
    tool_label.set_visible(false);
    shelf.append(&tool_label);

    let swatch_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    swatch_row.set_valign(gtk::Align::Center);
    let mut color_btns: Vec<gtk::ToggleButton> = Vec::with_capacity(ALL_COLORS.len());
    for color in ALL_COLORS {
        let button = gtk::ToggleButton::new();
        button.add_css_class("swatch-btn");
        button.add_css_class(color.css_class());
        button.set_size_request(18, 18);
        button.set_halign(gtk::Align::Center);
        button.set_valign(gtk::Align::Center);
        button.set_hexpand(false);
        button.set_vexpand(false);
        button.set_tooltip_text(Some(color.label()));
        button.update_property(&[gtk::accessible::Property::Label(color.label())]);
        if let Some(first) = color_btns.first() {
            button.set_group(Some(first));
        } else {
            button.set_active(true);
        }
        swatch_row.append(&button);
        color_btns.push(button);
    }
    let color_btns: [gtk::ToggleButton; 7] =
        color_btns.try_into().expect("ALL_COLORS has seven entries");
    shelf.append(&swatch_row);

    let swatch_sep = gtk::Separator::new(gtk::Orientation::Vertical);
    shelf.append(&swatch_sep);

    // Redact mode group (Blur | Pixel | Black) + strength (Soft | Strong).
    let redact_mode_box = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    redact_mode_box.add_css_class("seg-group");
    redact_mode_box.set_valign(gtk::Align::Center);
    redact_mode_box.set_visible(false);
    let mut redact_mode_btns: Vec<gtk::ToggleButton> = Vec::with_capacity(3);
    for (index, (label, tip)) in [
        ("Blur", "Smooth blur"),
        ("Pixel", "Pixelate (use Black for secrets)"),
        ("Black", "Opaque blackout (recommended for secrets)"),
    ]
    .into_iter()
    .enumerate()
    {
        let button = gtk::ToggleButton::with_label(label);
        button.add_css_class("seg-btn");
        button.set_tooltip_text(Some(tip));
        if let Some(first) = redact_mode_btns.first() {
            button.set_group(Some(first));
        }
        if index == 2 {
            button.set_active(true);
        }
        redact_mode_box.append(&button);
        redact_mode_btns.push(button);
    }
    let redact_mode_btns: [gtk::ToggleButton; 3] = redact_mode_btns
        .try_into()
        .expect("redact modes has three entries");
    shelf.append(&redact_mode_box);

    let redact_str_sep = gtk::Separator::new(gtk::Orientation::Vertical);
    redact_str_sep.set_visible(false);
    shelf.append(&redact_str_sep);

    let redact_str_box = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    redact_str_box.add_css_class("seg-group");
    redact_str_box.set_valign(gtk::Align::Center);
    redact_str_box.set_visible(false);
    let redact_soft_btn = gtk::ToggleButton::with_label("Soft");
    redact_soft_btn.add_css_class("seg-btn");
    let redact_strong_btn = gtk::ToggleButton::with_label("Strong");
    redact_strong_btn.add_css_class("seg-btn");
    redact_strong_btn.set_group(Some(&redact_soft_btn));
    redact_strong_btn.set_active(true);
    redact_str_box.append(&redact_soft_btn);
    redact_str_box.append(&redact_strong_btn);
    shelf.append(&redact_str_box);

    // Stroke / font size group (visual dots: small, medium, large).
    let size_box = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    size_box.add_css_class("seg-group");
    size_box.set_valign(gtk::Align::Center);
    let mut size_btns: Vec<gtk::ToggleButton> = Vec::with_capacity(MarkupStrokeSize::ALL.len());
    for (size, dot_px) in MarkupStrokeSize::ALL.into_iter().zip([5, 8, 12]) {
        let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        dot.add_css_class("stroke-dot");
        dot.set_size_request(dot_px, dot_px);
        dot.set_halign(gtk::Align::Center);
        dot.set_valign(gtk::Align::Center);
        let button = gtk::ToggleButton::builder().child(&dot).build();
        button.add_css_class("seg-btn");
        button.add_css_class("seg-dot-btn");
        button.set_tooltip_text(Some(size.tooltip()));
        button.update_property(&[gtk::accessible::Property::Label(size.tooltip())]);
        if let Some(first) = size_btns.first() {
            button.set_group(Some(first));
        }
        if size == MarkupStrokeSize::Medium {
            button.set_active(true);
        }
        size_box.append(&button);
        size_btns.push(button);
    }
    let size_btns: [gtk::ToggleButton; 3] = size_btns
        .try_into()
        .expect("MarkupStrokeSize::ALL has three entries");
    shelf.append(&size_box);

    // Box style group (Outline | Fill).
    let box_style_sep = gtk::Separator::new(gtk::Orientation::Vertical);
    shelf.append(&box_style_sep);

    let box_style_box = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    box_style_box.add_css_class("seg-group");
    box_style_box.set_valign(gtk::Align::Center);
    let box_outline_btn = gtk::ToggleButton::with_label("Outline");
    box_outline_btn.add_css_class("seg-btn");
    box_outline_btn.set_tooltip_text(Some("Outlined box"));
    box_outline_btn.set_active(true);
    let box_fill_btn = gtk::ToggleButton::with_label("Fill");
    box_fill_btn.add_css_class("seg-btn");
    box_fill_btn.set_group(Some(&box_outline_btn));
    box_fill_btn.set_tooltip_text(Some("Box with translucent tint"));
    box_style_box.append(&box_outline_btn);
    box_style_box.append(&box_fill_btn);
    shelf.append(&box_style_box);

    // Text style group (Pill | Plain).
    let text_style_sep = gtk::Separator::new(gtk::Orientation::Vertical);
    text_style_sep.set_visible(false);
    shelf.append(&text_style_sep);

    let text_style_box = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    text_style_box.add_css_class("seg-group");
    text_style_box.set_valign(gtk::Align::Center);
    text_style_box.set_visible(false);
    let text_pill_btn = gtk::ToggleButton::with_label("Pill");
    text_pill_btn.add_css_class("seg-btn");
    text_pill_btn.set_tooltip_text(Some("High-contrast label pill"));
    text_pill_btn.set_active(true);
    let text_plain_btn = gtk::ToggleButton::with_label("Plain");
    text_plain_btn.add_css_class("seg-btn");
    text_plain_btn.set_group(Some(&text_pill_btn));
    text_plain_btn.set_tooltip_text(Some("Plain text with subtle halo"));
    text_style_box.append(&text_pill_btn);
    text_style_box.append(&text_plain_btn);
    shelf.append(&text_style_box);

    let revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideUp)
        .transition_duration(220)
        .reveal_child(false)
        .halign(gtk::Align::Center)
        .child(&shelf)
        .build();

    MarkupInspector {
        revealer,
        tool_label,
        swatch_row,
        swatch_sep,
        color_btns,
        size_box,
        size_btns,
        box_style_sep,
        box_style_box,
        box_outline_btn,
        box_fill_btn,
        redact_mode_box,
        redact_mode_btns,
        redact_str_sep,
        redact_str_box,
        redact_soft_btn,
        redact_strong_btn,
        text_style_sep,
        text_style_box,
        text_pill_btn,
        text_plain_btn,
    }
}

/// Focused Quick Markup toolbar that replaces normal controls while drawing.
fn build_markup_controls() -> MarkupControls {
    let markup_controls = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    markup_controls.set_halign(gtk::Align::Center);
    markup_controls.add_css_class("markup-controls");

    let draw_group = gtk::Box::new(gtk::Orientation::Horizontal, 3);
    draw_group.set_halign(gtk::Align::Center);
    let annotate_group = gtk::Box::new(gtk::Orientation::Horizontal, 3);
    annotate_group.set_halign(gtk::Align::Center);

    let tool_specs = [
        (
            "kina-markup-select-symbolic",
            "Select / move",
            "Select, move, restyle, or delete annotations (V)",
        ),
        ("kina-markup-box-symbolic", "Draw box", "Draw a box (B)"),
        (
            "kina-markup-arrow-symbolic",
            "Draw arrow",
            "Draw an arrow (Shift+A)",
        ),
        (
            "kina-markup-pen-symbolic",
            "Freehand pen",
            "Freehand pen (P)",
        ),
        (
            "kina-markup-highlight-symbolic",
            "Highlighter",
            "Highlighter (H)",
        ),
        (
            "kina-markup-redact-symbolic",
            "Blur / Redact",
            "Blur or redact sensitive areas (R)",
        ),
        (
            "kina-markup-text-symbolic",
            "Text label",
            "Place a text label (T)",
        ),
    ];

    let mut tool_btns: Vec<gtk::ToggleButton> = Vec::with_capacity(7);
    for (index, (icon, label, tooltip)) in tool_specs.into_iter().enumerate() {
        let btn = gtk::ToggleButton::new();
        btn.set_icon_name(icon);
        btn.set_tooltip_text(Some(tooltip));
        btn.update_property(&[gtk::accessible::Property::Label(label)]);
        btn.add_css_class("markup-tool-btn");
        if index == 4 {
            btn.add_css_class("markup-highlight-btn");
        }
        if let Some(first) = tool_btns.first() {
            btn.set_group(Some(first));
        }
        if index == 1 {
            btn.set_active(true);
        }
        if index < 4 {
            draw_group.append(&btn);
        } else {
            annotate_group.append(&btn);
        }
        tool_btns.push(btn);
    }
    let tool_btns: [gtk::ToggleButton; 7] =
        tool_btns.try_into().expect("tool_specs has seven entries");

    let markup_tools = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    markup_tools.set_halign(gtk::Align::Center);
    markup_tools.append(&draw_group);
    markup_tools.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    markup_tools.append(&annotate_group);

    let markup_decisions = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    markup_decisions.set_halign(gtk::Align::Center);

    markup_decisions.append(&bar_button(
        "kina-edit-undo-symbolic",
        &Action::Undo.detailed_name(),
        "Undo last annotation (Ctrl+Z)",
    ));

    let cancel_btn = bar_button(
        "kina-window-close-symbolic",
        &Action::Markup.detailed_name(),
        "Cancel & discard annotations (A or Escape)",
    );
    cancel_btn.update_property(&[gtk::accessible::Property::Label("Cancel Quick Markup")]);
    cancel_btn.add_css_class("markup-cancel");
    markup_decisions.append(&cancel_btn);

    let copy_split = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    copy_split.add_css_class("markup-split-cta");
    copy_split.add_css_class("empty");
    copy_split.set_valign(gtk::Align::Center);

    let copy_label = gtk::Label::new(Some("Copy"));
    let copy_content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    copy_content.set_halign(gtk::Align::Center);
    copy_content.append(&gtk::Image::from_icon_name("kina-edit-copy-symbolic"));
    copy_content.append(&copy_label);

    let copy_btn = gtk::Button::builder().child(&copy_content).build();
    copy_btn.set_action_name(Some(&Action::MarkupCopy.detailed_name()));
    copy_btn.set_tooltip_text(Some("Copy annotated image (Ctrl+C)"));
    copy_btn.add_css_class("flat");
    copy_btn.add_css_class("markup-copy-primary");

    let copy_divider = gtk::Separator::new(gtk::Orientation::Vertical);
    copy_divider.add_css_class("markup-copy-divider");

    let copy_menu = gio::Menu::new();
    copy_menu.append(
        Some("Copy & close  (Ctrl+Shift+C)"),
        Some(&Action::MarkupCopyAndClose.detailed_name()),
    );
    copy_menu.append(
        Some("Save copy as…  (Ctrl+S)"),
        Some(&Action::MarkupSaveCopy.detailed_name()),
    );
    let clear_section = gio::Menu::new();
    clear_section.append(
        Some("Clear all  (C)"),
        Some(&Action::MarkupClear.detailed_name()),
    );
    copy_menu.append_section(None, &clear_section);

    let copy_menu_btn = gtk::MenuButton::builder()
        .icon_name("kina-go-down-symbolic")
        .tooltip_text("Save copy or clear all")
        .build();
    defer_menu(&copy_menu_btn, &copy_menu);
    copy_menu_btn.update_property(&[gtk::accessible::Property::Label("More markup options")]);
    copy_menu_btn.add_css_class("flat");
    copy_menu_btn.add_css_class("markup-copy-more");

    copy_split.append(&copy_btn);
    copy_split.append(&copy_divider);
    copy_split.append(&copy_menu_btn);
    markup_decisions.append(&copy_split);

    let markup_controls_separator = gtk::Separator::new(gtk::Orientation::Vertical);
    markup_controls.append(&markup_tools);
    markup_controls.append(&markup_controls_separator);
    markup_controls.append(&markup_decisions);

    MarkupControls {
        controls: markup_controls,
        separator: markup_controls_separator,
        tool_btns,
        copy_split,
        copy_label,
        copy_menu_btn,
    }
}

/// Transient bottom toast with an undo action (FR-5.2).
fn build_toast() -> (gtk::Revealer, gtk::Label, gtk::Button) {
    let toast_label = gtk::Label::new(None);
    let toast_undo = gtk::Button::with_label("Undo");
    toast_undo.set_action_name(Some(&Action::Undo.detailed_name()));
    toast_undo.add_css_class("accent-action");
    let toast_box = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    toast_box.add_css_class("osd-surface");
    toast_box.add_css_class("toast");
    toast_box.append(&toast_label);
    toast_box.append(&toast_undo);
    let toast_revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .transition_duration(240)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::End)
        .margin_bottom(76)
        .child(&toast_box)
        .build();
    (toast_revealer, toast_label, toast_undo)
}

/// Register the embedded icon bundle once, including when tests construct a Workspace.
fn register_icons(display: &gdk::Display) {
    static RESOURCES: std::sync::Once = std::sync::Once::new();
    RESOURCES.call_once(|| {
        gio::resources_register_include!("kina.gresource")
            .expect("the embedded viewer icon resource is valid");
    });
    gtk::IconTheme::for_display(display).add_resource_path("/io/github/TheRealShek/Kina/icons");
}

fn osd_button(icon: &str, action: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.set_action_name(Some(action));
    button.set_tooltip_text(Some(tooltip));
    button.add_css_class("flat");
    button.add_css_class("osd-btn");
    button.set_margin_start(12);
    button.set_margin_end(12);
    button.set_margin_top(12);
    button.set_margin_bottom(12);
    button
}

/// One cheat-sheet row, padded to `width`. The keys are padded *before*
/// escaping, so markup entities never count toward the column — `&lt;` is
/// one character on screen and four in the string. The width is measured
/// from the rows themselves rather than fixed, so a long accelerator
/// list widens the column instead of spilling out of it.
fn help_line(keys: &str, description: &str, width: usize) -> String {
    let escaped = glib::markup_escape_text(keys);
    let padding = width.saturating_sub(keys.chars().count());
    let mut line = String::with_capacity(escaped.len() + padding + description.len() + 10);
    line.push_str("<tt>");
    line.push_str(&escaped);
    line.extend(std::iter::repeat_n(' ', padding));
    line.push_str("</tt> ");
    line.push_str(description);
    line
}

fn bar_button(icon: &str, action: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.set_action_name(Some(action));
    button.set_tooltip_text(Some(tooltip));
    button.add_css_class("flat");
    button
}

pub(super) fn playback_speed_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    for rate in PLAYBACK_RATES {
        let item = gio::MenuItem::new(Some(&format_playback_rate(*rate)), None);
        item.set_action_and_target_value(
            Some(&Action::SpeedSet.detailed_name()),
            Some(&rate.to_variant()),
        );
        menu.append_item(&item);
    }
    menu
}

fn viewer_css(background: &str) -> String {
    format!(
        r#"
        window {{ background-color: {background}; }}
        .chrome {{
            transition: opacity 220ms cubic-bezier(0.22, 1, 0.36, 1);
            opacity: 1;
        }}
        .chrome.invisible {{
            transition: opacity 320ms cubic-bezier(0.4, 0, 0.2, 1);
            opacity: 0;
        }}
        .osd-surface, .osd-btn, menubutton.info-bar > button {{
            background-color: rgba(12, 14, 18, 0.48);
            border: 1px solid rgba(255, 255, 255, 0.14);
            box-shadow: 0 4px 16px rgba(0, 0, 0, 0.24);
            color: #f4f6fa;
            border-radius: 11px;
            background-image: none;
            transition:
                background-color 140ms ease-out,
                border-color 140ms ease-out,
                color 140ms ease-out,
                box-shadow 140ms ease-out,
                opacity 140ms ease-out,
                transform 100ms ease-out;
        }}
        .osd-btn:hover, menubutton.info-bar > button:hover {{
            background-color: rgba(24, 28, 36, 0.64);
            border-color: rgba(255, 255, 255, 0.20);
        }}
        menubutton.info-bar {{
            background: transparent;
            border: none;
            box-shadow: none;
            padding: 0;
            margin: 12px;
        }}
        menubutton.info-bar > button {{
            padding: 0 13px;
            min-height: 38px;
        }}
        menubutton.info-bar > button:active {{
            background-color: rgba(34, 40, 50, 0.72);
            transform: scale(0.97);
        }}
        menubutton.info-bar > button:focus-visible {{
            outline: 2px solid var(--accent-bg-color, #b7e5d4);
            outline-offset: -3px;
        }}
        .info-bar .position {{ opacity: 0.70; }}
        .info-bar separator {{
            min-width: 1px;
            margin: 10px 2px;
            background-color: rgba(255, 255, 255, 0.22);
        }}
        .window-controls {{ padding: 2px; margin: 12px; }}
        .window-controls button, .window-controls menubutton > button,
        .osd-bar button, .osd-bar menubutton > button {{
            min-width: 38px;
            min-height: 38px;
            padding: 0;
            border-radius: 8px;
            color: #f4f6fa;
            background-color: transparent;
            background-image: none;
            border: none;
            box-shadow: none;
            transition:
                background-color 140ms ease-out,
                color 140ms ease-out,
                opacity 140ms ease-out,
                transform 100ms ease-out;
        }}
        .osd-bar button.text-control, .osd-bar menubutton.text-control > button,
        .osd-bar .markup-controls button.toggle.text-control {{
            min-width: 0;
            padding: 0 11px;
            font-weight: 500;
        }}
        .window-controls image, .osd-bar image, .osd-btn image {{
            -gtk-icon-size: 18px;
        }}
        .window-controls button:hover, .window-controls menubutton > button:hover,
        .osd-bar button:hover, .osd-bar menubutton > button:hover {{
            background-color: rgba(255, 255, 255, 0.13);
        }}
        .window-controls button:active, .window-controls menubutton > button:active,
        .osd-bar button:active, .osd-bar menubutton > button:active, .osd-btn:active {{
            background-color: rgba(255, 255, 255, 0.22);
            transform: scale(0.95);
        }}
        .window-controls button:focus-visible, .window-controls menubutton > button:focus-visible,
        .osd-bar button:focus-visible, .osd-bar menubutton > button:focus-visible,
        .osd-btn:focus-visible {{
            outline: 2px solid var(--accent-bg-color, #b7e5d4);
            outline-offset: -3px;
        }}
        .window-controls button:disabled, .window-controls menubutton > button:disabled,
        .osd-bar button:disabled, .osd-bar menubutton > button:disabled, .osd-btn:disabled {{
            color: rgba(244, 246, 250, 0.38);
        }}
        .osd-bar separator, .window-controls separator {{
            min-width: 1px;
            margin: 8px 2px;
            background-color: rgba(255, 255, 255, 0.20);
        }}
        .indicator {{
            transition: opacity 180ms cubic-bezier(0.22, 1, 0.36, 1);
            opacity: 1;
            background-color: rgba(12, 14, 18, 0.56);
            border: 1px solid rgba(255, 255, 255, 0.14);
            box-shadow: 0 4px 16px rgba(0, 0, 0, 0.24);
            color: #f4f6fa;
            padding: 6px 14px;
            margin: 12px;
            border-radius: 9px;
            font-weight: 500;
        }}
        .indicator.invisible {{
            transition: opacity 300ms ease;
            opacity: 0;
        }}
        .osd-btn {{
            min-width: 38px;
            min-height: 38px;
            padding: 0;
        }}
        .osd-bar {{ padding: 3px 5px; }}
        .markup-hint {{
            padding: 3px 10px;
            border-radius: 999px;
            font-size: 0.85em;
            color: rgba(244, 246, 250, 0.80);
        }}
        .markup-live-dot {{
            min-width: 6px;
            min-height: 6px;
            border-radius: 999px;
            background-color: var(--accent-bg-color, #b7e5d4);
        }}
        .markup-inspector {{
            padding: 4px 10px;
            border-radius: 999px;
            background-color: rgba(14, 17, 23, 0.68);
            border: 1px solid rgba(255, 255, 255, 0.10);
            box-shadow: 0 4px 14px rgba(0, 0, 0, 0.24);
        }}
        .markup-inspector separator {{
            min-width: 1px;
            margin: 4px 0;
            background-color: rgba(255, 255, 255, 0.16);
        }}
        .markup-inspector-label {{
            font-size: 0.76em;
            font-weight: 600;
            letter-spacing: 0.05em;
            color: rgba(244, 246, 250, 0.50);
        }}
        .markup-inspector button.toggle.swatch-btn {{
            min-width: 18px;
            min-height: 18px;
            padding: 0;
            margin: 0;
            border-radius: 999px;
            border: 2px solid transparent;
            box-shadow: none;
            background-image: none;
            transition: border-color 120ms ease-out, box-shadow 120ms ease-out, transform 100ms ease-out;
        }}
        .markup-inspector button.toggle.swatch-btn:hover {{
            transform: scale(1.12);
        }}
        .markup-inspector button.toggle.swatch-btn:checked {{
            border-color: #ffffff;
            box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.55);
        }}
        .markup-inspector button.toggle.swatch-red {{ background-color: #ef4444; }}
        .markup-inspector button.toggle.swatch-yellow {{ background-color: #facc15; }}
        .markup-inspector button.toggle.swatch-green {{ background-color: #22c55e; }}
        .markup-inspector button.toggle.swatch-pink {{ background-color: #f472b6; }}
        .markup-inspector button.toggle.swatch-blue {{ background-color: #38bdf8; }}
        .markup-inspector button.toggle.swatch-white {{
            background-color: #ffffff;
            border-color: rgba(0, 0, 0, 0.25);
        }}
        .markup-inspector button.toggle.swatch-ink {{
            background-color: #0f172a;
            border-color: rgba(255, 255, 255, 0.34);
        }}
        .markup-inspector button.toggle.swatch-white:checked {{
            border-color: var(--accent-bg-color, #b7e5d4);
        }}
        .markup-inspector button.toggle.swatch-ink:checked {{
            border-color: #ffffff;
        }}
        .markup-text-entry {{
            background-color: rgba(14, 17, 23, 0.90);
            color: #ffffff;
            border: 1px solid var(--accent-bg-color, #b7e5d4);
            border-radius: 8px;
            padding: 4px 10px;
            font-weight: 600;
            box-shadow: 0 6px 20px rgba(0, 0, 0, 0.45);
        }}
        .markup-inspector .seg-group {{
            background-color: transparent;
            border-radius: 7px;
            padding: 0;
        }}
        .markup-inspector .seg-group button.toggle.seg-btn {{
            min-width: 22px;
            min-height: 24px;
            padding: 0 9px;
            border-radius: 999px;
            border: none;
            box-shadow: none;
            background-color: transparent;
            background-image: none;
            color: rgba(244, 246, 250, 0.62);
            font-size: 0.84em;
            font-weight: 500;
            transition: background-color 120ms ease-out, color 120ms ease-out;
        }}
        .markup-inspector .seg-group button.toggle.seg-dot-btn {{
            min-width: 24px;
            padding: 0;
        }}
        .markup-inspector .stroke-dot {{
            border-radius: 999px;
            background-color: currentColor;
        }}
        .markup-inspector .seg-group button.toggle.seg-btn:hover {{
            background-color: rgba(255, 255, 255, 0.09);
            color: #f4f6fa;
        }}
        .markup-inspector .seg-group button.toggle.seg-btn:checked {{
            background-color: rgba(255, 255, 255, 0.18);
            color: #ffffff;
            font-weight: 600;
        }}
        .osd-bar .markup-controls button.toggle {{
            min-width: 36px;
            min-height: 36px;
            padding: 0;
            border-radius: 8px;
            color: rgba(244, 246, 250, 0.82);
            background-color: transparent;
            background-image: none;
            border: none;
            box-shadow: none;
            transition: background-color 140ms ease-out, color 140ms ease-out, transform 100ms ease-out;
        }}
        .osd-bar .markup-controls button.toggle:hover {{
            background-color: rgba(255, 255, 255, 0.12);
            color: #ffffff;
        }}
        .osd-bar .markup-controls button.toggle:active {{
            transform: scale(0.95);
        }}
        .osd-bar .markup-controls button.markup-cancel {{
            opacity: 0.65;
        }}
        .osd-bar .markup-controls button.markup-cancel:hover {{
            opacity: 1;
            background-color: rgba(239, 68, 68, 0.20);
            color: #fca5a5;
        }}
        .markup-split-cta {{
            border-radius: 8px;
            background-color: var(--accent-bg-color, #b7e5d4);
            color: var(--accent-fg-color, #102a23);
            transition: background-color 140ms ease-out, opacity 140ms ease-out;
        }}
        .markup-split-cta.empty {{
            background-color: transparent;
            color: rgba(244, 246, 250, 0.42);
        }}
        .osd-bar .markup-split-cta button.markup-copy-primary,
        .osd-bar .markup-split-cta menubutton.markup-copy-more > button {{
            min-height: 36px;
            border-radius: 0;
            color: inherit;
            background-color: transparent;
            background-image: none;
            font-weight: 600;
        }}
        .osd-bar .markup-split-cta button.markup-copy-primary {{
            min-width: 0;
            padding: 0 10px 0 11px;
            border-top-left-radius: 8px;
            border-bottom-left-radius: 8px;
        }}
        .osd-bar .markup-split-cta menubutton.markup-copy-more > button {{
            min-width: 26px;
            padding: 0 4px;
            border-top-right-radius: 8px;
            border-bottom-right-radius: 8px;
        }}
        .osd-bar .markup-split-cta button.markup-copy-primary:disabled {{
            color: rgba(244, 246, 250, 0.36);
        }}
        .osd-bar .markup-split-cta button.markup-copy-primary:hover,
        .osd-bar .markup-split-cta menubutton.markup-copy-more > button:hover {{
            background-color: rgba(0, 0, 0, 0.08);
        }}
        .osd-bar .markup-split-cta.empty menubutton.markup-copy-more > button:hover {{
            background-color: rgba(255, 255, 255, 0.10);
            color: #f4f6fa;
        }}
        .osd-bar .markup-split-cta separator.markup-copy-divider {{
            min-width: 1px;
            margin: 8px 0;
            background-color: rgba(16, 42, 35, 0.22);
        }}
        .osd-bar .markup-split-cta.empty separator.markup-copy-divider {{
            background-color: rgba(255, 255, 255, 0.14);
        }}
        .rotation-status {{
            padding: 0 6px;
            font-size: 0.92em;
            color: rgba(244, 246, 250, 0.84);
        }}
        .osd-bar .markup-controls button.toggle.markup-tool-btn:checked {{
            background-color: var(--accent-bg-color, #b7e5d4);
            color: var(--accent-fg-color, #102a23);
            box-shadow: 0 2px 8px rgba(0, 0, 0, 0.28);
        }}
        .osd-bar .markup-controls button.toggle.markup-tool-btn.markup-highlight-btn:not(:checked) {{
            color: #facc15;
        }}
        .osd-bar .markup-controls button.toggle.markup-tool-btn:checked:hover {{
            background-color: var(--accent-bg-color, #b7e5d4);
            color: var(--accent-fg-color, #102a23);
            opacity: 0.94;
        }}
        .osd-bar button.accent-action,
        .toast button.accent-action {{
            background-color: var(--accent-bg-color, #b7e5d4);
            color: var(--accent-fg-color, #102a23);
            font-weight: 600;
        }}
        .osd-bar button.accent-action:hover,
        .toast button.accent-action:hover {{
            opacity: 0.92;
        }}
        .osd-bar button.accent-action:disabled {{
            background-color: rgba(255, 255, 255, 0.12);
            color: rgba(244, 246, 250, 0.38);
        }}
        .toast {{
            background-color: rgba(14, 17, 23, 0.72);
            padding: 8px 14px;
        }}
        .toast button.accent-action {{
            border-radius: 7px;
            padding: 4px 12px;
            border: none;
            box-shadow: none;
            background-image: none;
        }}
        .status {{ color: #d8dee9; font-size: 1.1em; }}
        .status-hint {{ color: rgba(216, 222, 233, 0.65); font-size: 0.95em; }}
        .status-actions button {{
            background-color: rgba(12, 14, 18, 0.54);
            border: 1px solid rgba(255, 255, 255, 0.16);
            color: #f4f6fa;
            border-radius: 9px;
            padding: 6px 14px;
            background-image: none;
            transition:
                background-color 140ms ease-out,
                border-color 140ms ease-out,
                transform 100ms ease-out;
        }}
        .status-actions button:hover {{ background-color: rgba(28, 32, 42, 0.72); }}
        .status-actions button:active {{ transform: scale(0.96); }}
        .help {{
            background-color: rgba(12, 14, 18, 0.78);
            border: 1px solid rgba(255, 255, 255, 0.14);
            box-shadow: 0 6px 24px rgba(0, 0, 0, 0.32);
            color: #edf1f7;
            padding: 18px 24px;
            border-radius: 12px;
        }}
        popover.osd-popover > contents {{
            background-color: rgba(14, 17, 23, 0.78);
            border: 1px solid rgba(255, 255, 255, 0.15);
            box-shadow: 0 6px 24px rgba(0, 0, 0, 0.32);
            color: #f4f6fa;
            border-radius: 12px;
            transition: opacity 160ms cubic-bezier(0.22, 1, 0.36, 1);
        }}
        popover.osd-popover > arrow {{
            background-color: rgba(14, 17, 23, 0.78);
            border-color: rgba(255, 255, 255, 0.15);
        }}
        popover.metadata-popover > contents {{ padding: 12px 14px; }}
        .metadata-title {{ font-weight: 600; margin-bottom: 4px; }}
        .metadata-key {{ opacity: 0.68; min-width: 84px; }}
        .metadata-warning {{
            color: var(--accent-bg-color, #b7e5d4);
            font-size: 0.9em;
            margin-bottom: 4px;
        }}
        popover.audio-popover > contents {{ padding: 10px 12px; }}
        .popover-icon-btn {{
            min-width: 30px;
            min-height: 30px;
            padding: 0;
            border-radius: 7px;
            background-color: rgba(255, 255, 255, 0.06);
        }}
        .popover-icon-btn:hover {{ background-color: rgba(255, 255, 255, 0.14); }}
        .popover-icon-btn.muted, image.muted {{ color: #fca5a5; }}
        .popover-icon-btn.muted {{ background-color: rgba(252, 165, 165, 0.14); }}
        .popover-leading-icon {{
            min-width: 30px;
            min-height: 30px;
            color: rgba(244, 246, 250, 0.78);
            -gtk-icon-size: 16px;
        }}
        .speed-pills {{
            background-color: rgba(255, 255, 255, 0.05);
            border-radius: 8px;
            padding: 2px;
        }}
        button.speed-pill {{
            min-width: 0;
            min-height: 26px;
            padding: 2px 6px;
            border-radius: 6px;
            font-size: 0.85em;
            font-weight: 500;
            color: rgba(244, 246, 250, 0.80);
            background-color: transparent;
            box-shadow: none;
        }}
        button.speed-pill:hover {{
            background-color: rgba(255, 255, 255, 0.10);
            color: #f4f6fa;
        }}
        button.speed-pill.active {{
            background-color: var(--accent-bg-color, #b7e5d4);
            color: var(--accent-fg-color, #102a23);
            font-weight: 700;
        }}
        .status-dot {{
            min-width: 6px;
            min-height: 6px;
            border-radius: 999px;
            background-color: var(--accent-bg-color, #b7e5d4);
            border: 1px solid rgba(14, 17, 23, 0.9);
            margin-top: 6px;
            margin-right: 6px;
        }}
        scale.kina-slider trough {{
            min-height: 4px;
            border-radius: 999px;
            background-color: rgba(255, 255, 255, 0.22);
        }}
        scale.kina-slider highlight {{
            min-height: 4px;
            border-radius: 999px;
            background-color: var(--accent-bg-color, #b7e5d4);
        }}
        scale.kina-slider slider {{
            min-width: 14px;
            min-height: 14px;
            margin: -5px 0;
            border-radius: 999px;
            background-color: var(--accent-bg-color, #b7e5d4);
            border: 2px solid #161920;
            box-shadow: none;
        }}
        .osd-bar menubutton > button > box {{ padding: 0; }}
        .osd-bar menubutton.text-control > button {{ padding: 0 9px; }}
        .osd-bar menubutton.active-rate > button {{
            color: var(--accent-bg-color, #b7e5d4);
            font-weight: 600;
        }}
        "#
    )
}

fn apply_css(background: &str) {
    let css = viewer_css(background);
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&css);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// Both menus share command groups and put Move to Trash last after a divider.
/// `More` shows dynamic overflow sections only when narrow windows hide controls;
/// right-click keeps direct media actions available when the toolbar is hidden.
fn viewer_menu_models(
    overflow: &gio::Menu,
    markup: &gio::Menu,
    audio: &gio::Menu,
    subtitles: &gio::Menu,
) -> (gio::Menu, gio::Menu) {
    let open = open_menu_model();
    let file = handoff_menu_model();
    let view = gio::Menu::new();
    view.append(
        Some("Fit to Window"),
        Some(&Action::ZoomFit.detailed_name()),
    );
    view.append(
        Some("Actual Size"),
        Some(&Action::ZoomActual.detailed_name()),
    );
    let navigate = gio::Menu::new();
    navigate.append(Some("First File"), Some(&Action::First.detailed_name()));
    navigate.append(Some("Last File"), Some(&Action::Last.detailed_name()));
    let help = gio::Menu::new();
    help.append(
        Some("Keyboard Shortcuts"),
        Some(&Action::Help.detailed_name()),
    );
    let trash = gio::Menu::new();
    trash.append(Some("Undo"), Some(&Action::Undo.detailed_name()));
    trash.append(Some("Move to Trash"), Some(&Action::Trash.detailed_name()));

    let more = gio::Menu::new();
    more.append_section(None, &open);
    let groups = gio::Menu::new();
    groups.append_submenu(Some("File"), &file);
    groups.append_submenu(Some("View"), &view);
    groups.append_submenu(Some("Navigate"), &navigate);
    more.append_section(None, &groups);
    more.append_section(None, overflow);
    more.append_section(None, &help);
    more.append_section(None, &trash);

    let context = gio::Menu::new();
    context.append_section(None, &open);
    context.append_section(None, &file);
    context.append_section(None, &view);
    let rotation = gio::Menu::new();
    rotation.append(
        Some("Rotate Left"),
        Some(&Action::RotateCounterclockwise.detailed_name()),
    );
    rotation.append(
        Some("Rotate Right"),
        Some(&Action::RotateClockwise.detailed_name()),
    );
    context.append_section(None, &rotation);
    context.append_section(None, &navigate);
    context.append_section(None, markup);
    context.append_section(None, audio);
    context.append_section(None, subtitles);
    context.append_section(None, &help);
    context.append_section(None, &trash);

    (more, context)
}

fn handoff_menu_model() -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append(
        Some("Show in Files"),
        Some(&Action::ShowInFiles.detailed_name()),
    );
    menu.append(Some("Open With…"), Some(&Action::OpenWith.detailed_name()));
    menu
}

fn open_menu_model() -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append(Some("Open File…"), Some(&Action::OpenFile.detailed_name()));
    menu.append(
        Some("Open Folder…"),
        Some(&Action::OpenFolder.detailed_name()),
    );
    menu
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk4::prelude::MenuModelExt;

    #[test]
    #[ignore = "requires a Wayland session; run separately with --ignored --exact"]
    fn bundled_icons_render_monochrome_across_themes_and_scales() {
        gtk::init().expect("icon rendering test requires GTK");
        let display = gdk::Display::default().expect("Wayland display");
        register_icons(&display);
        let renderer = gtk::gsk::CairoRenderer::new();
        renderer
            .realize_for_display(&display)
            .expect("offscreen icon renderer");
        let directory = "/io/github/TheRealShek/Kina/icons/scalable/actions";
        let files = gio::resources_enumerate_children(directory, gio::ResourceLookupFlags::NONE)
            .expect("embedded viewer icons");

        for theme_name in ["Adwaita", "Yaru", "hicolor"] {
            let theme = gtk::IconTheme::new();
            theme.set_theme_name(Some(theme_name));
            theme.add_resource_path("/io/github/TheRealShek/Kina/icons");
            for file in &files {
                let name = file.strip_suffix(".svg").expect("SVG icon");
                for (logical_size, scale) in [(16, 1), (24, 1), (16, 2)] {
                    let icon = theme.lookup_icon(
                        name,
                        &[],
                        logical_size,
                        scale,
                        gtk::TextDirection::Ltr,
                        gtk::IconLookupFlags::empty(),
                    );
                    assert_eq!(
                        icon.file().expect("icon file").uri(),
                        format!("resource://{directory}/{file}"),
                        "{theme_name}: {name} must use the bundled artwork"
                    );
                    let size = logical_size * scale;
                    let snapshot = gtk::Snapshot::new();
                    icon.snapshot_symbolic(
                        &snapshot,
                        f64::from(size),
                        f64::from(size),
                        &[gdk::RGBA::WHITE; 4],
                    );
                    let node = snapshot.to_node().expect("visible icon");
                    let bounds = gtk::graphene::Rect::new(0.0, 0.0, size as f32, size as f32);
                    let texture = renderer.render_texture(&node, Some(&bounds));
                    let mut downloader = gdk::TextureDownloader::new(&texture);
                    downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
                    let (pixels, stride) = downloader.download_bytes();
                    let mut visible = 0;
                    for row in pixels.chunks(stride) {
                        for pixel in row[..size as usize * 4].as_chunks::<4>().0 {
                            if pixel[3] > 0 {
                                assert_eq!(pixel[0], pixel[1], "{name} contains color");
                                assert_eq!(pixel[1], pixel[2], "{name} contains color");
                                visible += 1;
                            }
                        }
                    }
                    assert!(visible > 10, "{theme_name}: {name} at {size}px is empty");
                    if name.contains("object-rotate-") {
                        let center = size as usize / 2;
                        assert_eq!(
                            pixels[center * stride + center * 4 + 3],
                            0,
                            "{name} must retain its open outline"
                        );
                    }
                }
            }
        }
        renderer.unrealize();
    }

    // Sections add separators, not rows or submenu depth.
    fn menu_rows(model: &gio::MenuModel) -> Vec<(String, Option<String>, Option<gio::MenuModel>)> {
        let mut rows = Vec::new();
        for index in 0..model.n_items() {
            if let Some(section) = model.item_link(index, gio::MENU_LINK_SECTION.as_str()) {
                rows.extend(menu_rows(&section));
                continue;
            }
            let attribute = |name| {
                model
                    .item_attribute_value(index, name, Some(glib::VariantTy::STRING))
                    .and_then(|value| value.str().map(str::to_owned))
            };
            // GTK resolves accelerators from the configured application actions.
            assert!(model.item_attribute_value(index, "accel", None).is_none());
            rows.push((
                attribute("label").expect("menu row has a label"),
                attribute("action"),
                model.item_link(index, gio::MENU_LINK_SUBMENU.as_str()),
            ));
        }
        rows
    }

    fn menu_actions(model: &gio::MenuModel) -> Vec<String> {
        menu_rows(model)
            .into_iter()
            .flat_map(|(_, action, submenu)| {
                if let Some(submenu) = submenu {
                    menu_actions(&submenu)
                } else {
                    action.into_iter().collect()
                }
            })
            .collect()
    }

    #[test]
    fn still_image_more_menu_has_expected_groups_and_trash_last() {
        let overflow = gio::Menu::new();
        let markup = gio::Menu::new();
        rebuild_markup_context(&markup, true);
        let (more, context) =
            viewer_menu_models(&overflow, &markup, &gio::Menu::new(), &gio::Menu::new());
        let rows = menu_rows(more.upcast_ref());
        assert_eq!(
            rows.iter().map(|row| row.0.as_str()).collect::<Vec<_>>(),
            [
                "Open File…",
                "Open Folder…",
                "File",
                "View",
                "Navigate",
                "Keyboard Shortcuts",
                "Undo",
                "Move to Trash",
            ]
        );
        for (index, actions) in [
            (2, [Action::ShowInFiles, Action::OpenWith]),
            (3, [Action::ZoomFit, Action::ZoomActual]),
            (4, [Action::First, Action::Last]),
        ] {
            let children = menu_rows(rows[index].2.as_ref().unwrap());
            assert_eq!(children.len(), 2);
            for (child, action) in children.iter().zip(actions) {
                assert_eq!(child.1.as_deref(), Some(action.detailed_name().as_str()));
                assert!(child.2.is_none());
            }
        }
        for (index, action) in [
            (0, Action::OpenFile),
            (1, Action::OpenFolder),
            (5, Action::Help),
            (6, Action::Undo),
            (7, Action::Trash),
        ] {
            assert_eq!(
                rows[index].1.as_deref(),
                Some(action.detailed_name().as_str())
            );
        }
        let more_actions = menu_actions(more.upcast_ref());
        let context_actions = menu_actions(context.upcast_ref());
        let mut expected_context = more_actions.clone();
        for action in [
            Action::RotateCounterclockwise,
            Action::RotateClockwise,
            Action::Markup,
        ] {
            assert!(!more_actions.contains(&action.detailed_name()));
            expected_context.push(action.detailed_name());
        }
        expected_context.sort();
        let mut actual_context = context_actions;
        actual_context.sort();
        assert_eq!(actual_context, expected_context);
    }

    #[test]
    fn context_menu_and_overflow_menu_follow_media_and_narrow_state() {
        let overflow = gio::Menu::new();
        let markup = gio::Menu::new();
        let audio_context = gio::Menu::new();
        let subtitle_context = gio::Menu::new();
        let (more, context) =
            viewer_menu_models(&overflow, &markup, &audio_context, &subtitle_context);
        let speed = playback_speed_menu();
        let audio = gio::Menu::new();
        let subtitles = gio::Menu::new();
        let changes = Rc::new(Cell::new(0));
        for section in [&markup, &audio_context, &subtitle_context] {
            let changes = changes.clone();
            section.connect_items_changed(move |_, _, _, _| changes.set(changes.get() + 1));
        }

        for (video, tracks, marking) in [
            (false, 0, true),
            (true, 1, false),
            (true, 2, false),
            (false, 0, false),
            (false, 0, true),
        ] {
            rebuild_markup_context(&markup, marking);
            rebuild_audio_context(&audio_context, &audio, video, tracks);
            rebuild_subtitle_context(&subtitle_context, &subtitles, video);
            let before = changes.get();
            rebuild_markup_context(&markup, marking);
            rebuild_audio_context(&audio_context, &audio, video, tracks);
            rebuild_subtitle_context(&subtitle_context, &subtitles, video);
            assert_eq!(changes.get(), before, "unchanged menu sections stay intact");

            let context_rows = menu_rows(context.upcast_ref());
            assert_eq!(
                context_rows.iter().any(|row| row.0 == "Audio Track"),
                video && tracks > 1
            );
            assert_eq!(context_rows.iter().any(|row| row.0 == "Subtitles"), video);
            assert!(!menu_actions(more.upcast_ref()).contains(&Action::Markup.detailed_name()));
            assert_eq!(
                menu_actions(context.upcast_ref()).contains(&Action::Markup.detailed_name()),
                marking
            );
            assert_eq!(
                context_rows.last().map(|row| row.0.as_str()),
                Some("Move to Trash")
            );
        }

        // Narrow image overflow exposes Rotate Left once in More.
        rebuild_overflow_menu(
            &overflow, true, false, false, false, &speed, &subtitles, &audio, 0,
        );
        let narrow_image_rows = menu_rows(more.upcast_ref());
        assert_eq!(
            narrow_image_rows
                .iter()
                .filter(|row| row.0 == "Rotate Left")
                .count(),
            1
        );

        // Narrow video overflow groups Speed and Tracks under Settings.
        rebuild_overflow_menu(
            &overflow, false, true, true, true, &speed, &subtitles, &audio, 2,
        );
        let narrow_video_rows = menu_rows(more.upcast_ref());
        let settings = narrow_video_rows
            .iter()
            .find(|row| row.0 == "Settings")
            .and_then(|row| row.2.as_ref())
            .expect("narrow video overflow adds Settings submenu");
        let settings_labels = menu_rows(settings)
            .into_iter()
            .map(|row| row.0)
            .collect::<Vec<_>>();
        assert_eq!(
            settings_labels,
            ["Playback Speed", "Subtitles", "Audio Track"]
        );
    }

    #[test]
    fn file_size_formatter_uses_human_readable_units() {
        assert_eq!(format_file_size(0), "0 B");
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(2048), "2.0 KiB");
        assert_eq!(format_file_size(5 * 1024 * 1024), "5.0 MiB");
    }

    #[test]
    #[ignore = "requires GTK/Wayland; run separately with --ignored --exact"]
    fn viewer_css_parses_without_errors() {
        gtk::init().expect("CSS parsing test requires GTK");
        let errors = Rc::new(RefCell::new(Vec::new()));
        let provider = gtk::CssProvider::new();
        let errors_clone = errors.clone();
        provider.connect_parsing_error(move |_, section, error| {
            errors_clone
                .borrow_mut()
                .push(format!("{}: {}", section.to_str(), error.message()));
        });
        provider.load_from_string(&viewer_css("#121212"));
        assert!(
            errors.borrow().is_empty(),
            "CSS parse errors: {:?}",
            errors.borrow()
        );
    }

    #[test]
    fn handoff_menu_uses_configurable_typed_actions() {
        let menu = handoff_menu_model();
        assert_eq!(menu.n_items(), 2);
        for (index, action) in [Action::ShowInFiles, Action::OpenWith]
            .into_iter()
            .enumerate()
        {
            let name = menu
                .item_attribute_value(index as i32, "action", Some(gtk4::glib::VariantTy::STRING))
                .unwrap();
            assert_eq!(name.str(), Some(action.detailed_name().as_str()));
            assert_eq!(Action::parse(action.name()), Some(action));
        }
    }

    #[test]
    fn both_open_actions_share_the_more_and_context_menu_model() {
        let menu = open_menu_model();
        assert_eq!(menu.n_items(), 2);
        let action = |index| {
            menu.item_attribute_value(index, "action", Some(gtk4::glib::VariantTy::STRING))
                .and_then(|value| value.str().map(str::to_owned))
        };
        assert_eq!(action(0), Some("win.open-file".to_string()));
        assert_eq!(action(1), Some("win.open-folder".to_string()));
    }

    #[test]
    fn cheat_sheet_rows_align_regardless_of_markup_escaping() {
        use super::help_line;

        // What the user actually sees in the key column, entities
        // resolved back to the one character each stands for.
        let visible = |s: &str| {
            s.split("<tt>")
                .nth(1)
                .unwrap()
                .split("</tt>")
                .next()
                .unwrap()
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&")
                .chars()
                .count()
        };
        let plain = help_line("Right", "Next image", 22);
        let escaped = help_line("<Control>z", "Undo", 22);
        assert!(plain.ends_with("</tt> Next image"), "{plain}");
        assert!(
            escaped.contains("&lt;Control&gt;z"),
            "markup must be escaped: {escaped}"
        );
        assert_eq!(visible(&plain), 22);
        assert_eq!(
            visible(&escaped),
            22,
            "an escaped key must occupy the same column: {escaped}"
        );
    }

    #[test]
    #[ignore = "requires an isolated Wayland session"]
    fn deferred_menu_opens_with_live_items_and_reuses_popover() {
        gtk::init().unwrap();
        let window = gtk::Window::new();
        let button = gtk::MenuButton::new();
        let menu = gio::Menu::new();
        defer_menu(&button, &menu);
        window.set_child(Some(&button));
        window.present();
        let settle = || {
            glib::MainContext::default().block_on(glib::timeout_future(Duration::from_millis(200)))
        };
        settle();
        assert!(button.popover().is_none());

        menu.append(Some("First"), None);
        button.popup();
        let popover = button.popover().unwrap();
        assert!(popover.is_visible());
        button.popdown();
        settle();
        menu.append(Some("Second"), None);
        button.popup();
        assert_eq!(button.popover().unwrap(), popover);
        assert_eq!(button.menu_model().unwrap().n_items(), 2);
        button.popdown();
        window.destroy();
    }

    #[test]
    #[ignore = "requires GTK; no windows mapped"]
    fn osd_controls_sync_mute_speed_tracks_and_zoom() {
        gtk::init().expect("OSD control test requires GTK");
        let gtk_app = gtk::Application::builder()
            .application_id("io.github.TheRealShek.Kina.Test")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        gtk_app.register(gio::Cancellable::NONE).unwrap();
        let app = super::super::App::new(&gtk_app, crate::config::Config::default());

        // Speed pills keep leading zeros and sync active state with rate.
        let labels: Vec<String> = app
            .speed_pills
            .iter()
            .filter_map(|(_, button)| button.label().map(|label| label.to_string()))
            .collect();
        assert_eq!(labels, vec!["0.5", "0.75", "1×", "1.25", "1.5", "2×"]);
        assert_eq!(app.speed_label.text().as_str(), "1×");
        assert!(!app.speed_btn.has_css_class("active-rate"));

        app.update_playback_rate(1.5);
        assert_eq!(app.speed_label.text().as_str(), "1.5×");
        assert!(app.speed_btn.has_css_class("active-rate"));
        assert!(
            app.speed_pills
                .iter()
                .find(|(rate, _)| (*rate - 1.5).abs() < f64::EPSILON)
                .unwrap()
                .1
                .has_css_class("active")
        );
        app.update_playback_rate(1.0);
        assert_eq!(app.speed_label.text().as_str(), "1×");
        assert!(!app.speed_btn.has_css_class("active-rate"));

        // Muting drops the displayed slider and label to 0% without losing saved volume.
        app.sync_volume_controls(0.75, false);
        assert_eq!(app.volume_scale.value(), 75.0);
        assert_eq!(app.volume_value_label.text().as_str(), "75%");
        app.sync_volume_controls(0.75, true);
        assert_eq!(app.volume_scale.value(), 0.0);
        assert_eq!(app.volume_value_label.text().as_str(), "0%");
        app.sync_volume_controls(0.75, false);
        assert_eq!(app.volume_scale.value(), 75.0);
        assert_eq!(app.volume_value_label.text().as_str(), "75%");

        // Tracks active dot appears only when subtitles or custom audio are active.
        assert!(!app.tracks_active_dot.property::<bool>("visible"));
        app.tracks_subtitle_active.set(true);
        app.update_tracks_indicator();
        assert!(app.tracks_active_dot.property::<bool>("visible"));
        app.tracks_subtitle_active.set(false);
        app.tracks_audio_custom.set(true);
        app.update_tracks_indicator();
        assert!(app.tracks_active_dot.property::<bool>("visible"));
        app.tracks_audio_custom.set(false);
        app.update_tracks_indicator();
        assert!(!app.tracks_active_dot.property::<bool>("visible"));

        // Zoom defaults to Fit with the Fit pill active and synced slider readout.
        assert_eq!(app.zoom_label.text().as_str(), "Fit");
        assert!(app.zoom_pills.fit.has_css_class("active"));
        assert!(!app.zoom_pills.actual.has_css_class("active"));
        assert!(!app.zoom_pills.double.has_css_class("active"));
    }
}
