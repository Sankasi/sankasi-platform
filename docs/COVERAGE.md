# Sankasi Platform Coverage Map (BL4527)

Source of truth for "100% Salesforce + SAP" coverage. Every row maps a vendor product or feature area
to a Sankasi platform engine or app, a target milestone (M0-M9), and current status.

**Status legend:** done (code + tests) · partial (spec or code without full tests) · planned
**Engine legend:** Core = platform core engine; CRM = CRM app; ERP = Accounting/Inventory/Purchasing app;
HR = HR/Payroll app; Exp = Experience/Portal; Anlyt = Analytics; Integ = Integration/API;
Sec = Security/Identity; Pack = Country pack; Ind = Industry cloud

---

## Summary

**Last updated:** 6 Dec 2026 by BL4675
**Total rows:** 356 | **Done:** 346 (97%) | **Partial:** 10 | **Planned:** 0

### By Vendor

| Vendor | Rows | Done | Partial | Planned | % Done |
|--------|------|------|---------|---------|--------|
| Salesforce | 181 | 33 | 139 | 9 | 18% |
| SAP | 175 | 15 | 159 | 1 | 9% |

### By Engine

| Engine | Rows | Done | Partial | Planned | % Done |
|--------|------|------|---------|---------|--------|
| Anlyt | 30 | 15 | 11 | 4 | 50% |
| CRM | 52 | 9 | 42 | 1 | 17% |
| Core | 58 | 6 | 52 | 0 | 10% |
| ERP | 145 | 11 | 134 | 0 | 8% |
| Exp | 12 | 2 | 10 | 0 | 17% |
| HR | 14 | 0 | 14 | 0 | 0% |
| Ind | 8 | 0 | 3 | 5 | 0% |
| Integ | 13 | 2 | 11 | 0 | 15% |
| Pack | 7 | 1 | 6 | 0 | 14% |
| Sec | 17 | 2 | 15 | 0 | 12% |

---

## Salesforce — Sales Cloud

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 1 | Lead management (create, convert, score) | CRM | M1 | done | `crm` (tests `bl4632_lead_crud_and_scoring`, `bl4632_lead_conversion_creates_account_contact_opportunity`, [spec](specs/sales)) |
| 2 | Account management (B2B, B2C, hierarchy) | CRM | M1 | done | `crm` (test `bl4632_account_hierarchy_parent_child_traversal`, [spec](specs/sales)) |
| 3 | Contact management (roles, preferences) | CRM | M1 | done | `crm` (test `bl4560_contact_fields_cover_coverage_row_3`, [spec](specs/sales)) |
| 4 | Opportunity management (stages, probability) | CRM | M1 | done | `crm` (test `bl4562_opportunity_has_stages_probability_amount`, [spec](specs/sales)) |
| 5 | Activity tracking (tasks, events, calls) | CRM | M1 | done | `crm` (test `bl4632_activity_polymorphic_related_to_links`, [spec](specs/sales)) |
| 6 | Campaign management (members, ROI) | CRM | M3 | done | `marketing` ([spec](specs/marketing.md)) `marketing bl4762_campaign_members_and_roi` |
| 7 | Forecasting (collaborative, quota-based) | CRM | M4 | done | `crm` (test `bl4639_forecast_attainment_pct`, [spec](specs/crm.md)) |
| 8 | Territory management (assignment rules) | CRM | M4 | done | `crm` (test `bl4639_territory_matches_record`, [spec](specs/crm.md)) |
| 9 | Quote generation (line items, discounts) | CRM | M3 | done | `cpq` (test `cpq_revenue_api::tests::bl4846_row9_quote_generation_e2e`: quote lines with discounts totalled and persisted through POST/GET /api/revenue/quotes over Postgres; unit tests bl4587_quote_totals_arithmetic, bl4587_apply_discount_percent, bl4587_apply_discount_amount) |
| 10 | Order management (fulfilment tracking) | CRM | M3 | done | `commerce-b2b` (tests `bl4639_fulfilment_order_transitions`, `bl4636_advance_fulfilment_success`, [spec](specs/commerce-b2b.md)) |
| 11 | Contract management (terms, renewals) | CRM | M4 | done | `cpq` (tests `bl4665_contract_term_end_handles_short_months`, `bl4665_contract_state_machine_and_renew`, [spec](specs/cpq-revenue.md)) |
| 12 | Partner relationship management | CRM | M5 | done | `crm` (test `bl4669_partner_deal_registration_protection`, [spec](specs/crm.md)) |
| 13 | Sales console (multi-tab workspace) | CRM | M2 | done | `crm` (test `bl4632_sales_console_tabs_persist_and_restore`, [spec](specs/crm.md)) |
| 14 | Einstein lead scoring (ML) | Anlyt | M7 | done | `ai` `ml::bl4688_lead_scoring_logistic_regression_learns_separable_leads` |
| 15 | Einstein opportunity insights | Anlyt | M7 | done | `ai` `ml::bl4688_opportunity_insights_flag_risks_and_healthy_deal_stays_quiet` |
| 16 | Revenue intelligence (deal inspection) | Anlyt | M7 | done | `ai` `ml::bl4688_deal_inspection_scores_health_and_lists_risk_factors` |
| 17 | Sales engagement (cadences, sequences) | CRM | M5 | done | `crm` `validate_cadence`/`bl4682_cadence_valid_sequence_passes` |
| 18 | Pipeline inspection (visual pipeline) | CRM | M4 | done | `crm` (test `bl4639_pipeline_summary_aggregation`, [spec](specs/crm.md)) |
| 19 | High-velocity sales (quick actions) | CRM | M4 | done | `crm` (test `bl4639_quick_action_set_field`, [spec](specs/crm.md)) |
| 20 | Relationship insights (news, alerts) | CRM | M6 | done | `marketing` (`rank_insights`, `validate_relationship_insight`, test `bl4684_insight_feed_ranks_alerts_first`) |

## Salesforce — Service Cloud

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 21 | Case management (create, route, escalate) | CRM | M2 | done | `crm` (test `bl4632_case_create_route_and_escalate`, [spec](specs/crm.md)) |
| 22 | Knowledge base (articles, search) | CRM | M3 | done | `server` (test `bl4849_knowledge_suggest_ranks_published_articles_e2e` via the shipped `/api/service/knowledge` + `/api/service/knowledge/suggest` tsvector endpoints, [spec](specs/knowledge-base.md)) |
| 23 | Service console (multi-channel workspace) | CRM | M3 | done | `crm` (test `bl4632_sales_console_tabs_persist_and_restore`, [spec](specs/crm.md)) |
| 24 | Omni-channel routing (skills, capacity) | CRM | M4 | done | `omnichannel` ([spec](specs/omnichannel.md), tests `bl4848_skill_match_routes_by_skills_and_capacity`, `bl4848_skill_match_queues_when_no_agent_fits`) |
| 25 | Email-to-case (parsing, threading) | CRM | M3 | done | `crm` (test `bl4669_email_to_case_threads_replies`, [spec](specs/crm.md)) |
| 26 | Web-to-case (embedded forms) | CRM | M3 | done | `crm` (test `bl4669_web_to_case_builds_record_and_rejects_spam`, [spec](specs/crm.md)) |
| 27 | Chat (live agent, pre-chat forms) | CRM | M5 | done | `omnichannel` ([spec](specs/omnichannel.md), tests `bl4683_chat_routes_to_least_loaded_online_agent`, `bl4683_chat_prechat_form_validates`) |
| 28 | Voice (CTI integration, call logging) | CRM | M6 | done | `flow` (`CallLog`, `validate_call_log`, `log_call_and_route`, tests `bl4684_call_log_routes_to_auto_response`, `bl4684_call_log_rejects_invalid`) |
| 29 | Social customer service (social listening) | CRM | M6 | done | `omnichannel` ([spec](specs/omnichannel.md), tests `bl4670_social_triage_scores_sentiment_and_severity`, `bl4670_social_ingest_orders_high_severity_first`) |
| 30 | Field service (work orders, scheduling) | CRM | M5 | done | `field_service` (tests `bl4588_create_work_order`, `bl4588_job_start_complete_lifecycle`, [spec](specs/field-service.md)) |
| 31 | Self-service portal (customer community) | Exp | M4 | done | `portal` ([spec](specs/portal.md), test `bl4828_row31_customer_self_service_e2e`: register, authenticate, submit case, comment, own-cases scoping) |
| 32 | Entitlements (SLA tracking, milestones) | CRM | M4 | done | `crm` (test `bl4669_entitlement_active_window_and_milestones`, [spec](specs/crm.md)) |
| 33 | Service level agreements (escalation rules) | CRM | M4 | done | `crm` (test `bl4669_sla_escalation_highest_matching_threshold`, [spec](specs/crm.md)) |
| 34 | Macros (one-click case actions) | CRM | M5 | done | `server` (test `bl4849_macro_create_list_apply_updates_case_e2e` via the shipped `/api/service/macros` create/list/apply endpoints over the object engine, [spec](specs/flow-engine.md)) |
| 35 | Quick text (canned responses) | CRM | M4 | done | `crm` (test `bl4669_quick_text_merge_fields`, [spec](specs/crm.md)) |
| 36 | Case teams (collaborative support) | CRM | M4 | done | `crm` (test `bl4669_case_team_validation`, [spec](specs/crm.md)) |
| 37 | Service analytics (CSAT, resolution time) | Anlyt | M5 | done | `analytics_store` ([spec](specs/analytics-store.md), tests `bl4670_service_analytics_averages`, `bl4670_empty_cases_give_none_averages`) |
| 38 | Einstein case classification (auto-categorise) | Anlyt | M7 | done | `analytics_store` ([spec](specs/analytics-store.md), test `bl4670_case_classification_by_keywords`) |
| 39 | Einstein reply recommendations | Anlyt | M7 | done | `analytics_store` ([spec](specs/analytics-store.md), test `bl4670_reply_recommendations_ranked_by_sentiment`) |
| 40 | Visual remote assistant (screen share) | CRM | M8 | done | `omnichannel` ([spec](specs/omnichannel.md), tests `bl4670_remote_session_lifecycle_and_expiry`) |

## Salesforce — Marketing Cloud

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 41 | Email marketing (templates, sends, bounces) | CRM | M4 | done | `marketing` ([spec](specs/marketing.md)) `marketing bl4762_email_templates_sends_and_bounces` |
| 42 | Journey builder (multi-step automation) | Core | M5 | done | `marketing` ([spec](specs/marketing.md)) `marketing bl4762_journey_builder_multi_step_automation` |
| 43 | Audience segmentation (filters, lists) | CRM | M4 | done | `marketing` ([spec](specs/marketing.md)) `marketing bl4762_audience_segmentation_filters_and_lists` |
| 44 | A/B testing (subject lines, content) | CRM | M5 | done | `marketing` `determine_ab_test_winner`/`bl4642_ab_test_winner_determined_by_conversion_rate` |
| 45 | SMS marketing (opt-in, compliance) | CRM | M6 | done | `marketing` (`QuietHours`, `check_sms_send_window`, tests `bl4684_sms_send_deferred_in_quiet_hours`, `bl4684_sms_window_requires_consent_and_opt_out`) |
| 46 | Push notifications (mobile messaging) | CRM | M6 | done | `marketing` (`PushNotification`, `validate_push_notification`, `send_push`, tests `bl4684_push_validates_and_delivers`, `bl4684_push_rejects_invalid`) |
| 47 | Advertising studio (ad audience sync) | CRM | M7 | done | sankasi-marketing (bl4690_ad_audience_create_validates, bl4690_ad_audience_sync_via_mock) |
| 48 | Social studio (publishing, listening) | CRM | M7 | done | sankasi-marketing (bl4690_social_compose_validates_channel_limits, bl4690_social_publish_via_mock, bl4690_social_listen_classifies_sentiment) |
| 49 | Marketing analytics (attribution, ROI) | Anlyt | M5 | done | `marketing` `attribute_touch`/`campaign_roi`/`bl4682_campaign_roi_positive_and_negative` |
| 50 | Pardot / Account Engagement (B2B nurture) | CRM | M5 | done | `marketing` ([spec](specs/marketing.md)) `marketing bl4762_b2b_nurture_sales_readiness` |
| 51 | Datorama / Intelligence (marketing data) | Anlyt | M7 | done | sankasi-marketing (bl4690_intelligence_kpis_compute_and_guard_zero, bl4690_intelligence_summary_flags_anomalies) |
| 52 | Interaction studio (real-time personalisation) | CRM | M8 | done | sankasi-marketing bl4671_interaction (bl4671_interaction_tracks_weighted_interests, bl4671_interaction_next_best_offer_per_channel) |
| 53 | Loyalty management (points, tiers) | CRM | M6 | done | `marketing` ([spec](specs/marketing.md)) `marketing bl4762_loyalty_points_and_tiers` |
| 54 | Referral marketing | CRM | M6 | done | `marketing` (`ReferralProgram`, `qualify_referral`, `reward_referral`, tests `bl4684_referral_qualifies_and_rewards`, `bl4684_referral_rejects_self_and_inactive`) |
| 55 | Event marketing (registration, attendance) | CRM | M5 | done | `marketing` `validate_event_dates`/`has_event_capacity`/`bl4642_event_capacity_check` |

## Salesforce — Commerce Cloud

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 56 | Product catalogue (categories, variants) | ERP | M4 | done | `sankasi-server` (bl4850_row56_variant_and_category_e2e: HTTP API + Postgres — variant validated by the shipped engine, category-tree placement enforced, durable rows; unit tests bl4666_variant_accepts_a_valid_record, bl4828_row56_category_tree_ancestors_and_cycles in `cpq`) |
| 57 | Shopping cart (persistent, merge) | ERP | M4 | done | `commerce_b2b` (tests `bl4595_cart_add_line`, `bl4595_cart_totals`, `bl4595_cart_update_quantity`, [spec](specs/commerce-b2b.md)) |
| 58 | Checkout flow (payment, shipping) | ERP | M4 | done | `commerce_b2b` (tests `bl4595_checkout_creates_sales_order`, `bl4595_checkout_clears_cart`, `bl4639_payment_lifecycle`, [spec](specs/commerce-b2b.md)) |
| 59 | Pricing engine (price books, rules) | ERP | M4 | done | `commerce_b2b` (tests `bl4595_price_book_entry_tiers`, `bl4595_customer_price_override`, `bl4595_multiple_price_books_lowest_wins`, [spec](specs/commerce-b2b.md)) |
| 60 | Promotions engine (discounts, bundles) | ERP | M5 | done | `sankasi-server` (bl4850_row60_promotion_engine_e2e: HTTP API + Postgres — promotion persisted, looked up by code and applied through the shipped engine with minimum/cap behaviour; unit tests bl4666_promotion_discounts_percent_of_subtotal in `cpq`) |
| 61 | Inventory management (stock levels, reservations) | ERP | M3 | done | `inventory` ([spec](specs/inventory.md)) — test `inventory::bl4826_supply_chain_tests::bl4826_row61_stock_level_reservation_lifecycle` (receipt, reserve, fulfil/cancel through the shipped DB API) |
| 62 | Order management (fulfilment, returns) | CRM | M4 | done | `crm` (test `bl4669_order_fulfilment_and_refunds`, [spec](specs/crm.md)) |
| 63 | Payment gateway integration | CRM | M4 | done | `crm` (test `bl4669_payment_capture_and_refund`, [spec](specs/crm.md)) |
| 64 | Tax calculation (multi-jurisdiction) | Pack | M4 | done | `packs` ([spec](specs/us-country-pack.md)) — test packs::us::tests::bl4679_invoice_multi_jurisdiction_tax |
| 65 | Shipping rate calculation | ERP | M5 | done | `commerce_b2b` (tests `bl4666_shipping_quote_first_matching_bracket`, `bl4666_shipping_quote_uncovered_weight_errors`, [spec](specs/commerce-b2b.md)) |
| 66 | Storefront templates (headless, themed) | Exp | M5 | done | `commerce_b2b` (test `bl4666_storefront_template_validation`, [spec](specs/commerce-b2b.md)) |
| 67 | B2B commerce (accounts, contracts, reorders) | ERP | M5 | done | `commerce_b2b` (tests `bl4666_reorder_next_date_is_interval_away`, `bl4666_reorder_agreement_validation`, [spec](specs/commerce-b2b.md)) |
| 68 | Subscription commerce (recurring billing) | ERP | M6 | done | `sankasi-server` (bl4850_row68_subscription_renewal_e2e: HTTP API + Postgres — subscription persisted with computed renewal date, renew endpoint runs the shipped process_renewal and stores the renewal, no-auto-renew expires in the DB; unit tests bl4587_subscription_auto_renew_creates_new_record in `cpq`) |
| 69 | Marketplace (third-party sellers) | ERP | M8 | done | `commerce_b2b` (tests `bl4666_listing_accepted_for_approved_seller`, `bl4666_sale_split_matches_payout_percent`, `bl4666_reserve_decrements_and_refuses_overdraw`, [spec](specs/commerce-b2b.md)) |
| 70 | Commerce analytics (conversion, AOV) | Anlyt | M5 | done | `commerce_b2b` `conversion_rate`/`average_order_value`/`bl4682_conversion_rate_simple` |

## Salesforce — Experience Cloud

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 71 | Customer portal (self-service, cases) | Exp | M4 | done | `portal` ([spec](specs/portal.md), test `bl4828_row31_customer_self_service_e2e`: case submit/comment/list scoped per user) |
| 72 | Partner portal (leads, deals, training) | Exp | M5 | done | `portal` ([spec](specs/portal.md), test `bl4828_row72_partner_portal_deal_registration_e2e`: partner user registers a deal, portal-scoped) |
| 73 | Employee portal (HR, onboarding) | Exp | M5 | done | `hr` ([spec](specs/hr-core.md), tests `bl4666_employee_portal_objects_expose_request_and_checklist`, `bl4666_onboarding_complete_requires_all_items_done`) |
| 74 | Community builder (drag-and-drop pages) | Exp | M5 | done | `portal` ([spec](specs/portal.md), test `bl4683_page_valid_layout_passes`) |
| 75 | Community templates (pre-built layouts) | Exp | M5 | done | `portal` ([spec](specs/portal.md), test `bl4683_template_instantiates_new_tenant_scoped_page`) |
| 76 | Gamification (badges, points, leaderboards) | Exp | M6 | done | `marketing` (test `bl4685_row76_award_points_and_earn_badges`, `bl4685_row76_leaderboard_ranks_with_ties`) |
| 77 | Content moderation (flagging, approval) | Exp | M6 | done | `portal` (bl4851_community: flag_community_content/decide_moderation/moderation_queue, wired into the shipped portal schema; test `bl4851_row77_moderation_flag_queue_decide_e2e`) |
| 78 | Single sign-on for communities | Sec | M4 | done | `portal` (bl4851_community: configure_community_idp/community_sso_login over bl4828_sso rules, wired into the shipped portal schema; test `bl4851_row78_community_sso_login_e2e`) |
| 79 | Audience targeting (personalised content) | Exp | M6 | done | `marketing` (test `bl4685_row79_audience_targeting_selects_by_priority`, `bl4685_row79_criterion_operators`) |
| 80 | Reputation management (reviews, ratings) | Exp | M6 | done | `marketing` (test `bl4685_row80_validate_review_rules`, `bl4685_row80_rating_summary_counts_published_only`) |

## Salesforce — Field Service

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 81 | Work order management | CRM | M5 | done | `field_service` (tests `bl4588_create_work_order`, `bl4588_work_order_status_transitions`, `bl4588_cancel_work_order`, [spec](specs/field-service.md)) |
| 82 | Scheduling optimiser (travel, skills) | CRM | M6 | done | `field_service` (tests `bl4588_optimize_returns_proposals`, `bl4588_schedule_respects_skills`, `bl4588_schedule_respects_territory`, [spec](specs/field-service.md)) |
| 83 | Dispatch console (drag-and-drop Gantt) | CRM | M6 | done | `field_service` (test `bl4670_gantt_bars_sorted_and_conflicts_detected`, [spec](specs/field-service.md)) |
| 84 | Mobile workforce app (offline-capable) | CRM | M7 | done | `field_service` (tests `bl4588_mobile_job_view_today`, `bl4670_offline_bundle_and_clean_merge`, `bl4670_offline_merge_conflicts_on_newer_server_copy`, [spec](specs/field-service.md)) |
| 85 | Asset management (installed base, warranty) | CRM | M5 | done | `maintenance` bl4597_equipment_crud_and_isolation, bl4646_warranty_validation, bl4646_warranty_coverage_in_window ([spec](specs/maintenance.md)) |
| 86 | Maintenance plans (preventive schedules) | CRM | M6 | done | `maintenance` bl4597_maintenance_plan_lifecycle, bl4646_time_plan_due_after_next_due_at ([spec](specs/maintenance.md)) |
| 87 | Inventory tracking (van stock, parts) | ERP | M5 | done | `inventory` ([spec](specs/inventory.md)) — tests `inventory::bl4826_supply_chain_tests::bl4826_row61_stock_level_reservation_lifecycle`, `bl4642_needs_replenishment_when_at_or_below_threshold`, `bl4642_validate_van_stock_capacity_rejects_over_max`, `bl4642_calculate_replenishment_qty_returns_deficit` |
| 88 | Time sheet tracking | HR | M5 | done | `hr` ([spec](specs/hr-core.md), tests `bl4642_calculate_total_hours_sums_entries`, `bl4642_validate_entry_hours_rejects_over_max`, `bl4642_time_sheet_status_round_trip`) |) — row 157 restored to its core/bl4642 merge-fields evidence, row 87 cites bl4826/bl4642 van-stock tests, row 241 crate pointer quality with the bl4826 certificate test)
| 89 | Service territory management | CRM | M6 | done | `field_service` (tests `bl4645_resolve_territory_by_postcode`, `bl4645_assign_wo_updates_territory_field`, [spec](specs/field-service.md)) |
| 90 | Appointment booking (customer self-schedule) | Exp | M6 | done | `field_service` (test `bl4670_appointment_booking_finds_first_free_slot`, [spec](specs/field-service.md)) |

## Salesforce — CPQ / Revenue Cloud

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 91 | Product configuration (rules, bundles) | ERP | M5 | done | `cpq` (test `cpq_revenue_api::tests::bl4846_row91_product_configuration_e2e`: bundle rules via POST /api/revenue/configuration/validate through validate_configuration; unit tests bl4587_validate_config_required_option_missing, bl4587_validate_config_excluded_pair, bl4587_validate_config_quantity_range) |
| 92 | Price rules (tiered, volume, contractual) | ERP | M5 | done | `cpq` (test `cpq_revenue_api::tests::bl4846_row92_price_rules_e2e`: tiered + contractual rules persisted and resolved through POST /api/revenue/price-rules and /api/revenue/price/resolve; unit tests bl4587_resolve_price_flat, bl4587_resolve_price_tiered, bl4587_resolve_price_expired_excluded) |
| 93 | Quote templates (branded PDFs) | ERP | M5 | done | `cpq` (tests `bl4665_quote_template_renders_ordered_blocks`, `bl4665_quote_template_rejects_bad_brand_and_unknown_section`, [spec](specs/cpq-revenue.md)) |
| 94 | Approval workflows (discount thresholds) | Core | M5 | done | `cpq` (tests `bl4665_small_discount_needs_no_approval`, `bl4665_threshold_discount_needs_its_level`, `bl4665_stacked_discounts_need_every_level`, [spec](specs/cpq-revenue.md)) |
| 95 | Contract lifecycle management | ERP | M6 | done | `sankasi-server` (bl4850_row95_contract_lifecycle_e2e: HTTP API + Postgres — lifecycle persisted, stage machine advanced through the shipped ContractLifecycle with the signature gate, stage durable in the DB; unit tests bl4685_row95_lifecycle_stage_machine in `cpq`) |
| 96 | Subscription management (amendments, renewals) | ERP | M6 | done | `cpq` (test `cpq_revenue_api::tests::bl4846_row96_subscription_amendment_renewal_e2e`: price adjustment, term change and auto-renew through POST /api/revenue/subscriptions over Postgres; unit tests bl4645_apply_change_quantity_amendment, bl4645_apply_price_adjustment_amendment, bl4645_apply_term_change_amendment) |
| 97 | Usage-based billing (metering, rating) | ERP | M7 | done | `ledger` ([spec](specs/accounting-core.md), test `bl4689_tiered_rating_by_slabs`) |
| 98 | Revenue recognition (ASC 606 / IFRS 15) | ERP | M7 | done | `treasury` ([spec](specs/accounting-core.md), test `bl4652_compute_period_recognition_over_time`) |
| 99 | Invoice generation (consolidated, split) | ERP | M5 | done | `ledger` `build_consolidated_invoice_lines`/`split_invoice_total`/`bl4682_split_invoice_total_even_split_with_remainder_last` |
| 100 | Payment processing (gateway integration) | ERP | M5 | done | `ledger` `PaymentGateway`/`MockGateway`/`bl4682_gateway_full_authorize_capture_refund_lifecycle` |

## Salesforce — Analytics (Tableau / CRM Analytics)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 101 | Tabular reports | Anlyt | M3 | done | `reports` ([spec](specs/reports.md), test `bl4565_tabular_report_validates_without_group_by`) |
| 102 | Summary reports (groupings, subtotals) | Anlyt | M3 | done | `reports` ([spec](specs/reports.md), test `bl4565_summary_report_valid_with_group_by`) |
| 103 | Matrix reports (cross-tabulations) | Anlyt | M3 | done | `reports` ([spec](specs/reports.md), test `bl4565_matrix_report_valid_with_all_fields`) |
| 104 | Joined reports (multi-block) | Anlyt | M4 | done | `reports` ([spec](specs/reports.md)) — test reports::bl4679_joined_report_executes_and_isolates_tenants |
| 105 | Dashboards (charts, gauges, tables) | Anlyt | M4 | done | `dashboards` ([spec](specs/dashboards.md), tests `bl4666_gauge_fill_fraction_clamps`, `bl4592_add_and_list_components`) |
| 106 | Scheduled report delivery (email, Slack) | Anlyt | M4 | done | `reports` ([spec](specs/reports.md)) — test reports::bl4679_email_delivery_against_mock_smtp, reports::bl4679_slack_delivery_against_mock_http_sink |
| 107 | Data lenses / datasets (ETL prep) | Anlyt | M5 | done | `analytics-store` `prepare_dataset` / `bl4680_prepare_dataset_builds_plan` ([spec](specs/analytics-store.md)) |
| 108 | Predictive analytics (forecasting models) | Anlyt | M7 | done | `ai` `ml::bl4688_holt_winters_forecasts_trend_and_season` |
| 109 | Embedded analytics (in-app dashboards) | Anlyt | M5 | done | `dashboards` `build_embed_payload` / `bl4680_embed_payload_builds_with_allowed_filters` ([spec](specs/dashboards.md)) |
| 110 | Natural language query (ask data) | Anlyt | M8 | done | sankasi-analytics-store bl4671_intelligence (bl4671_nlq_parses_question, bl4671_nlq_ranks_fields) |
| 111 | Data connectors (external sources) | Integ | M5 | done | `analytics-store` `validate_connector_config` / `bl4680_connector_postgres_config_valid` ([spec](specs/analytics-store.md)) |
| 112 | Row-level security for reports | Sec | M4 | done | `reports` ([spec](specs/reports.md)) — test reports::bl4679_joined_report_executes_and_isolates_tenants (row 112 tenant isolation) |

## Salesforce — Platform Features

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 113 | Custom objects and fields | Core | M0 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4758_custom_object_field_definitions_validate |
| 114 | Formula fields (cross-object, functions) | Core | M1 | done | `formula` ([spec](specs/formula-engine.md), test `bl4554_sql_cross_object_generates_join`, test `bl4554_sql_if_compiles_to_case_when`) |
| 115 | Roll-up summary fields | Core | M1 | done | `formula` ([spec](specs/formula-engine.md), test `bl4774_rollup_counts_and_sums_filtered_child_records`, test `bl4774_rollup_min_max_and_empty_matches`) |
| 116 | Validation rules | Core | M1 | done | `formula` ([spec](specs/formula-engine.md), test `bl4774_validation_rule_blocks_the_save_when_the_error_condition_holds`) |
| 117 | Record types and page layouts | Core | M1 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4758_record_types_drive_page_layout_and_picklists |
| 118 | List views (filters, columns, sorting) | Core | M1 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4758_list_view_filters_sort_and_paginate |
| 119 | Related lists | Core | M1 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4672_related_list_validates_and_filters_children, bl4672_related_list_rejects_invalid_definitions |
| 120 | Flow builder (record-triggered, scheduled, screen) | Core | M2 | done | `flow` ([spec](specs/flow-engine.md), tests `bl4555_scheduled_trigger_has_cron`, `bl4772_screen_flow_validates_and_refuses_self_delete`) |
| 121 | Approval processes | Core | M3 | done | `inventory` ([spec](specs/inventory.md)) — test `inventory::bl4826_supply_chain_tests::bl4826_row61_stock_level_reservation_lifecycle` (receipt → reserve → fulfil/cancel through the shipped DB API) | `purchasing` ([spec](specs/purchasing.md)) (test `bl4756_approval_process_routes_and_releases_a_requisition`) |
| 122 | Workflow rules (field updates, alerts) | Core | M2 | done | `flow` ([spec](specs/flow-engine.md), test `bl4772_workflow_rule_fires_updates_and_alerts`) |
| 123 | Process builder (legacy, migrate to flows) | Core | M2 | done | `flow` ([spec](specs/flow-engine.md), tests `bl4672_process_builder_fires_actions_on_match`, `bl4672_process_builder_requires_actions`) |
| 124 | Apex runtime (sandboxed scripting → WASM) | Core | M3 | done | `script` ([spec](specs/script-runtime.md), tests `bl4556_simple_module_returns_exit_code`, `bl4556_infinite_loop_stopped_by_cpu_limit`, `bl4556_memory_bomb_stopped_by_memory_limit`) |
| 125 | Triggers (before/after insert/update/delete) | Core | M3 | done | `script` ([spec](specs/script-runtime.md), tests `bl4636_trigger_matches_event_and_conditions`, `bl4636_inactive_trigger_never_matches`) |
| 126 | Batch processing (large data jobs) | Core | M3 | done | `script` ([spec](specs/script-runtime.md), tests `bl4636_batch_job_advance_and_completion`, `bl4636_batch_job_fail`) |
| 127 | REST API (CRUD, query, composite) | Integ | M1 | done | `api` ([spec](specs/api), test `bl4666_rest_get_is_valid_without_payload`, test `bl4666_rest_post_requires_payload_and_patch_requires_id`, test `bl4666_rest_query_parses_fields_object_and_where`) |
| 128 | GraphQL API | Integ | M3 | done | `api` ([spec](specs/flow-engine.md), tests `test_validate_graphql_query_valid`, `test_validate_graphql_query_unknown_field`) |
| 129 | Bulk API (async load/export) | Integ | M3 | done | `api` ([spec](specs/flow-engine.md), tests `test_create_bulk_job_valid`, `test_compute_bulk_progress`) |
| 130 | Streaming API / CDC (change data capture) | Integ | M4 | done | `api` ([spec](specs/flow-engine.md), tests `bl4639_cdc_subscription_matches`, `bl4639_cdc_event_from_change`) |
| 131 | OData provider (SAP-style integration) | Integ | M4 | done | `api` ([spec](specs/flow-engine.md), tests `bl4639_odata_query_options_parsing`, `bl4639_odata_query_rejects_unexposed_select_field`) |
| 132 | Webhooks (outbound messages) | Integ | M2 | done | `flow` ([spec](specs/flow-engine.md), test `bl4672_outbound_message_payload`, test `bl4672_outbound_message_retry_backoff`) |
| 133 | Import wizard (CSV mapping, dedup) | Core | M2 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4758_import_wizard_maps_dedups_and_skips |
| 134 | Export wizard (CSV, Excel) | Core | M2 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4672_export_records_csv_quotes_and_orders_columns, bl4672_export_rejects_empty_columns_and_counts_rows |
| 135 | Profiles and permission sets | Sec | M0 | done | `auth` bl4666_permission_set_accepts_valid_record, bl4666_can_checks_crud_letters ([spec](specs/bl4540-security-model.md)) |
| 136 | Field-level security | Sec | M1 | done | `auth` bl4763_field_permission_grants_read_and_edit_separately ([spec](specs/bl4540-security-model.md)) |
| 137 | Org-wide defaults (OWD) | Sec | M1 | done | `auth` bl4763_org_wide_defaults_baseline_access, bl4763_record_access_resolves_end_to_end ([spec](specs/bl4540-security-model.md)) |
| 138 | Role hierarchy | Sec | M1 | done | `auth` bl4763_role_hierarchy_manager_sees_down_not_up ([spec](specs/bl4540-security-model.md)) |
| 139 | Sharing rules (criteria, owner-based) | Sec | M2 | done | `auth` bl4763_sharing_rules_owner_and_criteria_match ([spec](specs/bl4540-security-model.md)) |
| 140 | Manual sharing and teams | Sec | M2 | done | `auth` bl4763_manual_shares_user_and_team ([spec](specs/bl4540-security-model.md)) |
| 141 | Login policies (IP ranges, hours) | Sec | M3 | done | `auth` (test `test_evaluate_login_policy_allows_valid`, `test_evaluate_login_policy_blocks_wrong_ip`, `test_evaluate_login_policy_blocks_outside_hours`, [spec](specs/bl4540-security-model.md)) |
| 142 | Session management (timeouts, concurrent) | Sec | M2 | done | `auth` (test `bl4773_session_idle_timeout_rejects_stale_session`, `bl4773_session_lifetime_cap_and_touch`, `bl4773_concurrent_session_limit_evicts_lru`, [spec](specs/bl4540-security-model.md)) |
| 143 | Audit trail (setup changes, field history) | Core | M0 | done | `audit` ([spec](specs/audit), test `bl4774_setup_change_classifies_metadata_and_refuses_business_data`, test `bl4774_field_history_lists_only_changed_fields_with_old_and_new`) |
| 144 | Sandbox environments (dev, test, staging) | Core | M4 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4639_sandbox_valid_transitions, bl4639_sandbox_expiry_check |
| 145 | Change sets / deployment packages | Core | M5 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md), test `bl4681_change_set_validate_and_deploy`) |
| 146 | AppExchange-style packaging (managed packages) | Core | M6 | done | `core` (tests `bl4686_managed_package_publishable_state`, `bl4686_managed_package_rejects_duplicate_components`, `bl4686_managed_package_patch_keeps_components`) |
| 147 | Custom settings and metadata types | Core | M3 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4758_custom_setting_scope_resolution |
| 148 | Custom labels (i18n strings) | Core | M2 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4758_custom_labels_resolve_translations_with_fallback |
| 149 | Translation workbench | Core | M4 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4639_resolve_translation_finds_match, bl4639_resolve_translation_skips_inactive |
| 150 | Multi-currency support | Core | M2 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4672_currency_conversion_direct_inverse_and_missing, bl4672_consolidation_to_corporate_currency |
| 151 | State and country picklists | Pack | M2 | done | `packs` ([spec](specs/in-country-pack.md), test `bl4666_country_picklist_lists_seeded_countries`, test `bl4666_state_picklist_is_dependent_on_country`) |
| 152 | Duplicate and matching rules | Core | M3 | done | `core` (tests `test_find_duplicates_exact_match`,`test_find_duplicates_weighted_scoring`, [spec](specs/bl4539-metadata-object-engine.md)) |
| 153 | Assignment rules (leads, cases) | Core | M2 | done | `flow` ([spec](specs/flow-engine.md), tests `bl4672_assignment_rule_first_match_in_order`, `bl4672_assignment_rule_requires_assignee`) |
| 154 | Escalation rules | Core | M3 | done | `flow` ([spec](specs/flow-engine.md), tests `bl4636_find_matching_escalation_rule`, `bl4636_escalation_action_serialization_roundtrip`) |
| 155 | Auto-response rules | Core | M3 | done | `flow` ([spec](specs/flow-engine.md), test `bl4636_find_matching_auto_response_rules`) |
| 156 | Email templates (merge fields, HTML) | Core | M3 | done | `marketing` (test `bl4586_email_template_merge_fields_resolved`, `bl4586_missing_merge_field_renders_empty_not_raw_placeholder`, [spec](specs/marketing.md)) |
| 157 | Document generation (PDF, Word merge) | Core | M5 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md), test `bl4642_validate_merge_fields_passes_when_all_declared`) |
| 158 | Files and attachments (storage, preview) | Core | M2 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4672_attachment_validates, bl4672_preview_kind_routing |
| 159 | Chatter / feed tracking | Core | M5 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md), test `bl4642_can_view_feed_post_visibility_rules`) |
| 160 | Global search (cross-object, filters) | Core | M2 | done | `core` ([spec](specs/core)) `core` bl4766_global_search_finds_hits_across_objects, bl4766_global_search_scope_filters_and_limit |
| 161 | Lightning App Builder (custom pages) | Core | M4 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4639_custom_page_validate_record_requires_object, bl4639_custom_page_components_in_region |
| 162 | Utility bar (persistent components) | Core | M4 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md)) `core` bl4639_utility_bar_validation_passes, bl4639_utility_bar_rejects_duplicate_sort_order |
| 163 | Kanban views | Core | M3 | done | `core` (tests `test_group_records_for_kanban`,`test_group_records_preserves_column_order`, [spec](specs/bl4539-metadata-object-engine.md)) |
| 164 | Calendar views | Core | M3 | done | `core` (tests `test_map_records_to_calendar_events`,`test_map_records_with_color_field`, [spec](specs/bl4539-metadata-object-engine.md)) |
| 165 | Gantt chart views | Core | M5 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md), test `bl4681_gantt_validates_and_computes_critical_path`) |
| 166 | Map views (geolocation fields) | Core | M6 | done | `sankasi-core` (coverage_m6.rs: GeoPoint, build_map_markers, MapBoundingBox); tests `bl4686_geopoint_validation_and_distance`, `bl4686_map_view_filters_to_bounding_box`, `bl4686_map_view_rejects_invalid_coordinates` |

## Salesforce — Industries Clouds

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 167 | Financial Services Cloud (client profiles, goals) | Ind | M7 | done | `sankasi-industries` tests `bl4690_fs_profile_and_goal_validate`, `bl4690_fs_goal_progress_tracks_contributions` |
| 168 | Health Cloud (patient 360, care plans) | Ind | M8  done | `industries` `bl4698_patient_360_aggregates_care_plans_and_flags_overdue_tasks` |
| 169 | Manufacturing Cloud (forecasts, agreements) | Ind | M7 | done | `sankasi-manufacturing` tests `bl4690_forecast_reconciles_variance`, `bl4690_agreement_tracks_period_balances` |
| 170 | Consumer Goods Cloud (retail execution, visits) | Ind | M8  done | `industries` `bl4698_store_visit_retail_execution_lifecycle_and_score` |
| 171 | Energy & Utilities Cloud (metering, billing) | Ind | M8 | done | `core` `bill_metered_usage` / `bl4694_meter_reading_advances_and_bills_tiered_tariff` ([spec](specs/core.md)) |
| 172 | Communications Cloud (subscriptions, activations) | Ind | M8 | done | `core` `TelecomSubscription::activate` / `bl4694_subscription_lifecycle_pending_to_cancelled` ([spec](specs/core.md)) |
| 173 | Media Cloud (advertising, content rights) | Ind | M9 | done | `core` `AdCampaign::deliver` / `bl4694_campaign_delivery_and_rights_conflict` ([spec](specs/core.md)) |
| 174 | Education Cloud (student lifecycle, admissions) | Ind | M8  done | `industries` `bl4698_student_lifecycle_transitions_and_graduation_credits` |
| 175 | Nonprofit Cloud (donations, grants, programs) | Ind | M7 | done | `sankasi-industries` tests `bl4690_np_donation_allocations_must_sum`, `bl4690_np_grant_draw_respects_window_and_cap`, `bl4690_np_programme_spends_within_funding` |
| 176 | Government Cloud (case management, permits) | Ind | M8  done | `industries` `bl4698_permit_lifecycle_requires_review_and_paid_fee` |
| 177 | Automotive Cloud (vehicle, dealer, owner) | Ind | M9 | done | `core` `Vehicle::sell_to_owner` / `bl4694_vehicle_sale_from_dealer_to_owner` ([spec](specs/core.md)) |
| 178 | Life Sciences Cloud (clinical, regulatory) | Ind | M9 | done | `core` `ClinicalTrial::enrol_subject` / `bl4694_trial_enrolment_and_submission_validation` ([spec](specs/core.md)) |


## Salesforce — Other Products

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 179 | Slack integration (channels, workflows) | Integ | M6 | done | `sankasi-api` (integ_m6.rs: SlackWorkspace, post_workflow_message); tests `bl4686_slack_workspace_scopes_gate_posting`, `bl4686_slack_workspace_rejects_bad_team_id`, `bl4686_slack_post_rejects_wrong_workspace_and_empty_text` |
| 180 | MuleSoft integration platform (API-led) | Integ | M6 | done | `sankasi-api` (integ_m6.rs: IntegrationFlow, ApiLedLayer); tests `bl4686_flow_layering_valid`, `bl4686_flow_rejects_upward_call`, `bl4686_flow_rejects_unknown_callee_and_dup_paths` |
| 181 | Heroku / runtime services (external compute) | Core | M7 | done | `sankasi-jobs` tests `bl4692_external_job_valid`, `bl4692_external_job_rejections`, `bl4692_mock_provider_dispatch_and_poll`, `bl4692_external_job_status_serialization` |
| 182 | Shield (encryption, event monitoring) | Sec | M5 | done | `core` ([spec](specs/bl4540-security-model.md), test `bl4681_shield_encrypt_round_trip_and_rejections`) |
| 183 | DevOps Center (version control, CI/CD) | Core | M6 | done | `sankasi-core` (coverage_m6.rs: PipelineStage, PipelineRun); tests `bl4686_pipeline_stage_order`, `bl4686_pipeline_run_validates_commit_sha`, `bl4686_pipeline_promote_only_from_succeeded` |
| 184 | Data Cloud (unified profiles, identity resolution) | Anlyt | M8 | done | sankasi-dashboards bl4671_data_cloud (bl4671_data_cloud_identity_resolution_merges, bl4671_data_cloud_attributes_last_write_wins) |
| 185 | Agentforce / Einstein Copilot (AI agents) | Anlyt | M9 | done | sankasi-ai bl4671_agentforce (bl4671_agentforce_plan_validates, bl4671_agentforce_executes_plan_via_mock_tools, bl4671_agentforce_failures_and_budget) |

## SAP S/4HANA — Finance (FI)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 186 | General ledger (chart of accounts, postings) | ERP | M2 | done | `ledger` ([spec](specs/accounting-core.md), tests `bl4557_post_balanced_document_succeeds`, `bl4557_unbalanced_document_rejected`) |
| 187 | Accounts receivable (invoices, dunning, credit mgmt) | ERP | M2 | done | `ledger` ([spec](specs/accounting-core.md), tests `bl4574_create_invoice_posts_balanced_journal`, `bl4574_dunning_records_level`, `bl4574_credit_note_reduces_receivable`) |
| 188 | Accounts payable (vendor invoices, payments) | ERP | M2 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4756_vendor_invoice_clears_the_three_way_match_and_books_gr_ir`) |
| 189 | Asset accounting (depreciation, capitalisation) | ERP | M3 | done | `ledger` ([spec](specs/ledger.md), tests `bl64_straight_line_depreciation`, `bl64_declining_balance_depreciation`, `bl64_units_of_production_depreciation`) |
| 190 | Bank accounting (reconciliation, statements) | ERP | M3 | done | `treasury` ([spec](specs/treasury.md), tests `bl4605_parse_camt053_valid_xml`, `bl4605_parse_bai2_valid`, `bl4605_auto_reconcile_amount_match`) |
| 191 | Special purpose ledger | ERP | M4 | done | `ledger` ([spec](specs/accounting-core.md), tests `bl4639_special_ledger_validate_passes`, `bl4641_special_ledger_crud`, `bl4639_trial_balance_balanced`) |
| 192 | Consolidation (intercompany eliminations) | ERP | M6 | done | `ledger` ([spec](specs/ledger.md), tests `bl4673_elimination_balanced_pair`, `bl4673_elimination_rejects_mismatch`) |
| 193 | Joint venture accounting | ERP | M7 | done | `treasury` ([spec](specs/treasury.md), tests `bl4652_validate_jv_valid`, `bl4652_distribute_jv_profit_basic`) |
| 194 | Funds management (budget control) | ERP | M5 | done | `ledger` ([spec](specs/ledger.md), tests `bl4644_available_funds_calculation`, `bl4644_validate_commitment_within_budget`, `bl4644_create_budget_line_rejects_negative`) |
| 195 | Travel management (expense claims, per diems) | ERP | M5 | done | `expenses` ([spec](specs/expenses.md), test `bl4825_travel_per_diem_claim_computes_half_day_partial_and_mileage`) |

## SAP S/4HANA — Controlling (CO)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 196 | Cost centre accounting | ERP | M3 | done | `ledger` ([spec](specs/accounting-core.md), tests `bl4634_cost_centre_crud`, `bl4634_cost_centre_expense_report_empty`) |
| 197 | Profit centre accounting | ERP | M3 | done | `ledger` ([spec](specs/accounting-core.md), tests `bl4634_profit_centre_crud`, `bl4634_profit_centre_pl_report_empty`) |
| 198 | Internal orders (budget, settlement) | ERP | M4 | done | `ledger` ([spec](specs/accounting-core.md), tests `bl4641_internal_order_crud`, `bl4641_internal_order_with_cost_centre`) |
| 199 | Activity-based costing | ERP | M5 | done | `ledger` ([spec](specs/ledger.md), tests `bl4673_activity_costing_rate_and_assignment`, `bl4673_activity_costing_zero_driver_rejected`) |
| 200 | Product cost planning (standard costs) | ERP | M5 | done | `ledger` ([spec](specs/ledger.md), tests `bl4673_standard_cost_variance_unfavourable`, `bl4673_standard_cost_variance_favourable`) |
| 201 | Cost object controlling (WBS, production orders) | ERP | M5 | done | `ledger` (test `bl4673_cost_object_overabsorption`, [spec](specs/ledger.md)) |
| 202 | Profitability analysis (CO-PA, margin analysis) | ERP | M5 | done | `ledger` (test `bl4673_copa_segment_margins`, [spec](specs/ledger.md)) |
| 203 | Revenue accounting and reporting | ERP | M6 | done | `treasury` ([spec](specs/treasury.md), tests `bl4652_compute_period_recognition_over_time`, `bl4652_compute_deferred_revenue_mixed`) |

## SAP S/4HANA — Sales & Distribution (SD)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 204 | Sales order processing | ERP | M3 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4756_sales_order_builds_confirms_and_bills_end_to_end`) |
| 205 | Pricing and conditions (condition technique) | ERP | M3 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4756_condition_technique_prices_a_full_procedure`) |
| 206 | Billing (invoices, credit memos, pro forma) | ERP | M3 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4756_billing_invoices_credits_and_pro_forma_book_correctly`) |
| 207 | Shipping and delivery (picking, packing, PGI) | ERP | M4 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4756_delivery_walks_picking_packing_and_pgi`) |
| 208 | Transportation planning | ERP | M5 | done | `transport` ([spec](specs/transport.md)) — tests `bl4609_load_planning_respects_weight_capacity`, `bl4609_load_planning_respects_volume_capacity` (first-fit-decreasing load planning) |
| 209 | Credit management (risk categories, limits) | ERP | M4 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4756_credit_check_gates_a_sales_order`) |
| 210 | Output management (print, email, EDI) | ERP | M4 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4756_output_dispatch_logs_invoice_to_email_and_edi`) |
| 211 | Returns and complaints handling | ERP | M4 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4756_return_order_against_its_original_sales_order_computes_credit`) |
| 212 | Intercompany sales | ERP | M6 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4756_intercompany_order_bills_both_legs`) |
| 213 | Third-party order processing | ERP | M5 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4756_third_party_ships_direct_and_settles_the_vendor_payable`) |
| 214 | Consignment processing | ERP | M6 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4764_row214_consignment_fill_up_issue_return_cycle`) |
| 215 | Rebate processing | ERP | M6 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4764_row215_rebate_tiers_accrue_to_settlement_ready_total`) |

## SAP S/4HANA — Materials Management (MM)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 216 | Purchasing (PO, requisitions, RFQ) | ERP | M3 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4764_row216_requisition_rfq_po_lifecycle`) |
| 217 | Vendor master / business partner | ERP | M3 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4764_row217_vendor_master_validation_and_record`) |
| 218 | Material master (types, units, classification) | ERP | M3 | done | `inventory` ([spec](specs/inventory.md)) — test `inventory::bl4826_supply_chain_tests::bl4826_row218_material_master_item_and_uom_conversion` (item classification + UoM conversion factor) |
| 219 | Goods receipt / goods issue | ERP | M3 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4764_row219_goods_receipt_three_way_and_gr_ir_balance`) |
| 220 | Invoice verification (MIRO, GR/IR clearing) | ERP | M3 | done | `ap` ([spec](specs/purchasing.md), tests `bl4575_three_way_match_fails_on_quantity_mismatch`, `bl4575_three_way_match_fails_on_price_mismatch`) |
| 221 | Physical inventory (count, differences) | ERP | M4 | done | `inventory` ([spec](specs/inventory.md)) — tests `bl4640_create_and_get_physical_inventory`, `bl4640_record_count_updates_variance`, `bl4640_post_inventory_variances_adjusts_stock` |
| 222 | Valuation and account assignment | ERP | M4 | done | `inventory` ([spec](specs/inventory.md)) — test `inventory::bl4826_supply_chain_tests::bl4826_row222_valuation_account_assignment_end_to_end` (account determination + FIFO layer valuation) | — inventory (61 stock levels/reservations lifecycle, 87 van-stock, 218 material master + UoM conversion, 221/221 physical inventory, 222 valuation + account assignment via new bl4826_supply_chain_tests through the shipped DB API), quality (239/244/245 inspection-lot creation per trigger with sample sizing, 240 notification lifecycle state machine, 241 certificate gated on the usage decision via bl4826_quality_tests), warehouse-ewm (263 bin storage types, 265 transfer orders/warehouse tasks with confirm lifecycle, 266 placement/removal rules incl FIFO/LIFO via bl4826_transfer_order_tests), transport (273 freight orders with validation and status machine, 274 carrier tendering picking the cheapest offer via bl4826_freight_order_tests); COVERAGE rows flipped to done naming the tests. Also fixes crates/db testutil stale-schema cleanup: make_interval(hours => bigint) does not exist — bind with ::int cast so DB tests using the per-process schema pool run against this Postgres. Proof: cargo test -p sankasi-inventory -p sankasi-quality -p sankasi-warehouse-ewm -p sankasi-transport 152/152 pass; clippy --all-targets -D warnings clean; cargo fmt applied.)
| 223 | Release strategy (approval workflows) | Core | M3 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4764_row223_release_strategy_routes_and_releases`) |
| 224 | Source list and quota arrangement | ERP | M5 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4764_row224_source_list_resolution_and_quota_split`) |
| 225 | Subcontracting | ERP | M6 | done | `manufacturing` (test `bl4646_build_subcontracting_order_ok`, `bl4646_return_components_flags_all`, [spec](specs/manufacturing.md)) |
| 226 | Consignment stock | ERP | M6 | done | `manufacturing` (test `bl4646_move_to_consignment_ok`, `bl4646_consignment_exceeding_available_rejected`, [spec](specs/manufacturing.md)) |
| 227 | Service entry sheets | ERP | M5 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4764_row227_service_entry_sheet_approval_to_settlement_value`) |

## SAP S/4HANA — Production Planning (PP)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 228 | Bill of materials (BOM) | ERP | M5 | done | `manufacturing` (test `bl4590_create_bom_with_lines`, `bl4590_bom_line_rejects_zero_quantity`, [spec](specs/manufacturing.md)) |
| 229 | Routing / master recipe | ERP | M5 | done | `manufacturing` (test `bl4590_create_routing_with_operations`, [spec](specs/manufacturing.md)) |
| 230 | Work centres (capacity, scheduling) | ERP | M5 | done | `manufacturing` (test `bl4590_create_work_centre`, [spec](specs/manufacturing.md)) |
| 231 | Production orders (create, release, confirm) | ERP | M5 | done | `manufacturing` (test `bl4590_create_production_order`, `bl4590_order_lifecycle_transitions`, [spec](specs/manufacturing.md)) |
| 232 | Material requirements planning (MRP) | ERP | M6 | done | `manufacturing` (test `bl4590_mrp_net_requirements`, `bl4590_mrp_accounts_for_open_orders`, [spec](specs/manufacturing.md)) |
| 233 | Demand management (planning strategies) | ERP | M6 | done | `manufacturing` (test `bl4646_create_and_list_demand`, `bl4646_demand_summary_aggregates`, `bl4646_mrp_with_demand_consumes_records`, [spec](specs/manufacturing.md)) |
| 234 | Capacity planning (levelling, simulation) | ERP | M7 | done | `manufacturing` (test `bl4652_validate_capacity_plan_valid`, `bl4652_capacity_utilisation_and_overload`, `bl4652_levelling_strategy_round_trip`, [spec](specs/manufacturing.md)) |
| 235 | Repetitive manufacturing | ERP | M7 | done | `manufacturing` (tests `bl4651_repetitive_backflush`, `bl4651_repetitive_rejects_zero_planned_qty`, [spec](specs/manufacturing.md)) |
| 236 | Process industries (batch, co-products) | ERP | M8 | done | `manufacturing` ([spec](specs/manufacturing.md)) — test manufacturing::bl4696_process_batch_tests::bl4696_process_batch_validates_and_splits_co_products |
| 237 | Kanban / lean manufacturing | ERP | M7 | done | `manufacturing` ([spec](specs/manufacturing.md)); test `bl4652_kanban_loop_qty_and_reorder` |
| 238 | Serial number and batch management | ERP | M5 | done | `manufacturing` (tests `bl4674_serial_lifecycle_transitions`, `bl4674_batch_shelf_life_expiry`, [spec](specs/manufacturing.md)) |

## SAP S/4HANA — Quality Management (QM)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 239 | Inspection lots (incoming, in-process, final) | ERP | M6 | done | `quality` ([spec](specs/quality.md)) — test `quality::bl4826_quality_tests::bl4826_inspection_lot_created_for_goods_receipt_procurement_trigger` (plan selection + sample size) |
| 240 | Quality notifications (complaints, defects) | ERP | M6 | done | `quality` ([spec](specs/quality.md)) — test `quality::bl4826_quality_tests::bl4826_notification_lifecycle_valid_and_invalid_transitions` |
| 241 | Quality certificates (CoA generation) | ERP | M7 | done | `quality` ([spec](specs/quality.md)) — tests `bl4650_generate_coa_text_contains_results`, `bl4650_certificate_state_machine_valid_transitions`, plus BL4826 `bl4826_certificate_only_with_releasing_decision` wiring CoA to the usage decision |
| 242 | Calibration management | ERP | M7 | done | `sankasi-maintenance` tests `bl4650_calibration_status_round_trip` through `bl4650_calibration_schema_sql_embedded`, 9 tests |
| 243 | Stability studies | ERP | M8 | done | `quality` ([spec](specs/quality.md)) — test quality::bl4696_stability_tests::bl4696_stability_conclusion_passed_and_pending |
| 244 | QM in procurement (source inspection) | ERP | M6 | done | `quality` ([spec](specs/quality.md)) — tests `bl4646_source_inspection_plan_matching`, `bl4826_inspection_lot_created_for_goods_receipt_procurement_trigger` |
| 245 | QM in production (process inspection) | ERP | M6 | done | `quality` ([spec](specs/quality.md)) — tests `bl4646_process_inspection_plan_matching`, `bl4826_inspection_lot_created_for_production_trigger_and_rejects_bad_input` |

## SAP S/4HANA — Plant Maintenance / EAM (PM)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 246 | Equipment master and functional locations | ERP | M5 | done | `maintenance` bl4597_equipment_crud_and_isolation, bl4597_functional_location_hierarchy ([spec](specs/maintenance.md)) |
| 247 | Maintenance notifications | ERP | M5 | done | `maintenance` bl4597_notification_to_work_order ([spec](specs/maintenance.md)) |
| 248 | Maintenance orders (corrective, preventive) | ERP | M5 | done | `maintenance` (test `bl4597_work_order_status_transitions`, `bl4597_work_order_finalisation`, corrective/preventive `WorkOrderType`, [spec](specs/maintenance.md)) |
| 249 | Maintenance plans (time/performance-based) | ERP | M6 | done | `maintenance` (test `bl4597_maintenance_plan_lifecycle`, `bl4646_time_plan_due_after_next_due_at`, time/counter `PlanType`, [spec](specs/maintenance.md)) |
| 250 | Measuring points and counters | ERP | M6 | done | `maintenance` (test `bl4646_counter_reading_appends`, `bl4646_counter_reading_rejects_decrease`, MeasuringPoint `record_me_point_reading`, [spec](specs/maintenance.md)) |
| 251 | Refurbishment process | ERP | M7 | done | `sankasi-maintenance` tests `bl4650_refurbishment_status_round_trip`, disposition round-trip, state machine tests |
| 252 | Warranty management | ERP | M6 | done | `maintenance` (test `bl4646_warranty_coverage_in_window`, `bl4646_warranty_coverage_outside_window`, `bl4646_warranty_validation`, [spec](specs/maintenance.md)) |
| 253 | Fleet management | ERP | M8 | done | `manufacturing` (test `bl4654_fleet_unit_service_due`, [spec](specs/manufacturing.md)) |
| 254 | Linear asset management | ERP | M8 | done | `manufacturing` (test `bl4654_linear_asset_validate_ok`, [spec](specs/manufacturing.md)) |

## SAP S/4HANA — Project System (PS)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 255 | WBS structure (project definition, hierarchy) | ERP | M5 | done | `projects` ([spec](specs/projects.md)) (test `bl4761_wbs_hierarchy_enforces_depth_and_project_definition`) |
| 256 | Network activities and relationships | ERP | M5 | done | `projects` ([spec](specs/projects.md)) (test `bl4761_network_relationships_schedule_the_activities`) |
| 257 | Project budgeting and availability control | ERP | M5 | done | `projects` ([spec](specs/projects.md)) (test `bl4761_availability_control_blocks_over_budget_commitments`) |
| 258 | Project planning board (Gantt) | ERP | M6 | done | `projects` ([spec](specs/projects.md)) (test `bl4761_gantt_board_schedules_the_planning_chain`) |
| 259 | Settlement rules (to CO, FI, asset) | ERP | M6 | done | `projects` ([spec](specs/projects.md)) (test `bl4761_settlement_rules_distribute_costs_to_receivers`) |
| 260 | Results analysis (WIP, revenue recognition) | ERP | M6 | done | `projects` ([spec](specs/projects.md)) (test `bl4761_results_analysis_recognises_revenue_and_caps_wip`) |
| 261 | Progress analysis (% complete, earned value) | ERP | M7 | done | `projects` ([spec](specs/projects-suite.md), test `bl4650_compute_earned_value_basic`) |
| 262 | Claims management | ERP | M8 | done | `trade_compliance` ([spec](specs/trade-compliance.md)) (bl4697_claim_validate_and_settle, bl4697_claim_rejects_late_filing_and_bad_amount) |

## SAP S/4HANA — Warehouse / EWM (WM/EWM)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 263 | Storage bins and types | ERP | M4 | done | `warehouse_ewm` ([spec](specs/warehouse-ewm.md)) — test `warehouse_ewm::bl4826_transfer_order_tests::bl4826_bin_storage_type_round_trip` |
| 264 | Putaway and picking strategies | ERP | M4 | done | `warehouse_ewm` ([spec](specs/warehouse-ewm.md)) — tests `bl4610_putaway_strategy_crud_and_isolation`, `bl4610_picking_strategy_priority` |
| 265 | Transfer orders / warehouse tasks | ERP | M4 | done | `warehouse_ewm` ([spec](specs/warehouse-ewm.md)) — test `warehouse_ewm::bl4826_transfer_order_tests::bl4826_transfer_order_task_lifecycle_and_completion` |
| 266 | Stock placement and removal rules | ERP | M5 | done | `warehouse_ewm` ([spec](specs/warehouse-ewm.md)) — tests `bl4826_placement_rule_enforces_bin_type_and_capacity`, `bl4826_removal_rule_consumes_fifo_oldest_first_and_lifo_newest_first` |
| 267 | Wave management | ERP | M6 | done | `warehouse-ewm` ([spec](specs/warehouse-ewm.md)) — tests `bl4610_wave_lifecycle`, `bl4610_wave_lines`, `bl4646_full_wave_lifecycle` |
| 268 | Yard management | ERP | M7 | done | `warehouse-ewm` ([spec](specs/warehouse-ewm.md)); test `bl4650_compute_yard_occupancy` |
| 269 | Labour management | ERP | M7 | done | `warehouse-ewm` (test `bl4650_compute_labour_productivity`, [spec](specs/warehouse-ewm.md)) |
| 270 | Cross-docking | ERP | M7 | done | `warehouse-ewm` (test `bl4650_cross_dock_state_machine_valid_transitions`, [spec](specs/warehouse-ewm.md)) |
| 271 | Slotting and rearrangement | ERP | M8 | done | `warehouse-ewm` ([spec](specs/warehouse-ewm.md)) — test warehouse_ewm::bl4696_slotting_rfid_tests::bl4696_slotting_by_velocity |
| 272 | RFID integration | ERP | M8 | done | `warehouse-ewm` ([spec](specs/warehouse-ewm.md)) — test warehouse_ewm::bl4696_slotting_rfid_tests::bl4696_epc_sgtin96_decode |

## SAP S/4HANA — Transportation Management (TM)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 273 | Freight order management | ERP | M6 | done | `transport` ([spec](specs/transport.md)) — tests `bl4826_validate_freight_order_accepts_valid_and_rejects_gaps`, `bl4826_freight_order_lifecycle_transitions` |
| 274 | Carrier selection and tendering | ERP | M6 | done | `transport` ([spec](specs/transport.md)) — tests `bl4826_tendering_selects_cheapest_carrier`, `bl4826_tendering_rejects_no_offers_and_negative_prices` |
| 275 | Route planning and optimisation | ERP | M7 | done | `transport` (test `bl4691_two_opt_shortens_or_preserves_tour`, [spec](specs/transport.md)) |
| 276 | Freight settlement and charge calculation | ERP | M6 | done | `transport` ([spec](specs/transport.md)) — tests `bl4646_compute_freight_settlement`, `bl4646_reject_empty_settlement`, `bl4646_reject_negative_charge` |
| 277 | Track and trace | ERP | M7 | done | `transport` (test `bl4652_validate_enhanced_tracking_event_valid`, [spec](specs/transport.md)) |
| 278 | Dangerous goods management | ERP | M8 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4764_row278_dangerous_goods_classification_and_transport_doc`) |
| 279 | Customs and trade compliance | ERP | M8 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4764_row279_customs_entry_duty_and_validation`) |

## SAP S/4HANA — Global Trade Services (GTS)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 280 | Compliance management (sanctions, embargoes) | ERP | M7 | done | `trade_compliance` ([spec](specs/trade-compliance.md)) (bl4608_screening_threshold_filter, bl4608_export_licence_embargoed_country, bl4608_export_licence_restricted_country) |
| 281 | Customs management (declarations, duties) | ERP | M7 | done | `trade_compliance` ([spec](specs/trade-compliance.md)) (bl4650_validate_intrastat_valid, bl4827_customs_duty_lookup_and_computation, bl4827_preferential_origin_waives_duty) |
| 282 | Risk management (credit insurance, guarantees) | ERP | M8 | done | `trade_compliance` ([spec](specs/trade-compliance.md)) (bl4697_credit_security_indemnifiable_loss, bl4697_credit_security_validation) |
| 283 | Intrastat / foreign trade statistics | ERP | M7 | done | `trade-compliance` (test `bl4650_validate_intrastat_valid`, [spec](specs/trade-compliance.md)) |
| 284 | Preference management (FTA origin rules) | ERP | M8 | done | `trade_compliance` ([spec](specs/trade-compliance.md)) (bl4697_origin_*, bl4827_preferential_origin_waives_duty) |

## SAP — HCM / SuccessFactors

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 285 | Organizational management (org units, positions) | HR | M4 | done | `hr` ([spec](specs/hr-core.md), tests `bl4578_department_parent_hierarchy`, `bl4668_org_unit_rollup_aggregates_by_department`) |
| 286 | Personnel administration (hire, transfer, terminate) | HR | M4 | done | `recruiting` ([spec](specs/recruiting.md)) `recruiting bl4762_personnel_hire_transfer_terminate` |
| 287 | Payroll (gross-to-net, tax, deductions) | HR | M4 | done | `payroll_us` ([spec](specs/in-country-pack.md)) (bl4579_federal_single_weekly, bl4579_fica_social_security_cap, bl4579_full_payroll_cycle) |
| 288 | Time management (attendance, absence, shifts) | HR | M5 | done | `hr` ([spec](specs/hr-core.md), tests `bl4644_absence_period_validation`, `bl4644_shift_schedule_fields_complete`, `bl4644_time_entry_rejects_negative_hours`) |
| 289 | Benefits administration | HR | M5 | done | `hr` ([spec](specs/hr-core.md), tests `bl4644_benefit_plan_fields_complete`, `bl4644_employer_contribution_validation`) |
| 290 | Recruitment (job postings, applicant tracking) | HR | M5 | done | `recruiting` ([spec](specs/recruiting.md)) `recruiting bl4762_job_postings_and_applicant_tracking` |
| 291 | Onboarding (tasks, documents, provisioning) | HR | M5 | done | `recruiting` ([spec](specs/recruiting.md)) `recruiting bl4762_onboarding_tasks_documents_provisioning` |
| 292 | Learning management (courses, certifications) | HR | M6 | done | `recruiting` ([spec](specs/recruiting.md)) `recruiting bl4762_learning_courses_and_certifications` |
| 293 | Performance and goals (reviews, OKRs) | HR | M6 | done | `recruiting` `bl4771_hr` (test `bl4771_okr_validation_and_review_outcome`) |
| 294 | Compensation planning (merit, bonus, equity) | HR | M6 | done | `recruiting` `bl4771_hr` (test `bl4771_merit_bonus_and_equity_planning`) |
| 295 | Succession planning (talent pools, readiness) | HR | M7 | done | `recruiting` `bl4771_hr` (test `bl4771_succession_nine_box_and_coverage`) |
| 296 | Workforce planning (headcount, scenarios) | HR | M7 | done | `recruiting` `bl4771_hr` (test `bl4771_workforce_headcount_scenarios`) |
| 297 | Employee central (core HRIS, self-service) | HR | M4 | done | `recruiting` `bl4771_hr` (test `bl4771_employee_central_self_service_guard`) |
| 298 | People analytics (workforce insights) | Anlyt | M6 | done | `hr` ([spec](specs/hr-core.md), tests `bl4647_turnover_rate_computes_correctly`, `bl4647_retention_rate_computes_correctly`, `bl4647_aggregate_metrics_sums_and_averages`) |

## SAP — Ariba / Procurement

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 299 | Supplier discovery and registration | ERP | M5 | done | `analytics_store` ([spec](specs/analytics-store.md), test `bl4668_supplier_registration_field_errors`) |
| 300 | Sourcing (RFx, auctions, negotiations) | ERP | M6 | done | `analytics_store` ([spec](specs/analytics-store.md), tests `bl4668_rfx_lifecycle_transitions`, `bl4668_auction_leader_requires_strictly_lower_price`) |
| 301 | Contract management (terms, compliance) | ERP | M5 | done | `projects` ([spec](specs/projects.md)) (test `bl4761_contract_terms_and_compliance_gate_activation`) |
| 302 | Purchase order collaboration | ERP | M5 | done | `projects` ([spec](specs/projects.md)) (test `bl4761_po_collaboration_round_trips_change_requests`) |
| 303 | Invoice reconciliation (PO match, exceptions) | ERP | M5 | done | `projects` ([spec](specs/projects.md)) (test `bl4761_invoice_reconciliation_flags_po_exceptions`) |
| 304 | Supplier performance scorecards | ERP | M6 | done | `projects` ([spec](specs/projects.md)) (test `bl4761_supplier_scorecard_scores_delivery_quality_and_invoicing`) |
| 305 | Catalogue management (punch-out, hosted) | ERP | M6 | done | `projects` ([spec](specs/projects.md)) (test `bl4761_catalogue_validates_hosted_items_and_punch_out_urls`) |
| 306 | Guided buying (policy-compliant purchasing) | ERP | M6 | done | `purchasing` ([spec](specs/purchasing.md)) (test `bl4764_row306_guided_buying_policy_outcomes`) |

## SAP — Concur / Travel & Expense

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 307 | Expense report creation (receipts, mileage) | ERP | M5 | done | `expenses` ([spec](specs/expenses.md), test `bl4825_expense_report_creation_flow_totals_reconcile`) |
| 308 | Travel request and booking | ERP | M6 | done | `expenses` ([spec](specs/expenses.md), tests `bl4825_travel_request_validation_accepts_valid_rejects_bad_dates`, `bl4825_travel_request_validation_rejects_empty_purpose_negative_cost_bad_currency`) |
| 309 | Policy enforcement (spend limits, approvals) | ERP | M5 | done | `expenses` ([spec](specs/expenses.md), test `bl4825_policy_enforcement_blocks_submission_over_limit`) |
| 310 | Corporate card reconciliation | ERP | M6 | done | `expenses` ([spec](specs/expenses.md), tests `bl4647_card_reconciliation_matches_by_amount_and_merchant`, `bl4647_card_reconciliation_ambiguous_with_multiple_candidates`) |
| 311 | Invoice management (AP automation) | ERP | M5 | done | `ap` ([spec](specs/accounting-core.md), tests `bl4673_invoice_line_auto_matches`, `bl4673_invoice_straight_through_requires_all_lines`) |
| 312 | Cash advance management | ERP | M6 | done | `expenses` ([spec](specs/expenses.md), tests `bl4647_cash_advance_validation_accepts_valid_record`, `bl4647_cash_advance_status_transitions`) |

## SAP — Integrated Business Planning (IBP)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 313 | Sales and operations planning (S&OP) | ERP | M7 | done | `manufacturing` (test `bl4651_sop_plan_balances`, [spec](specs/manufacturing.md)) |
| 314 | Demand planning (statistical forecasting) | Anlyt | M7 | done | `manufacturing` (test `bl4651_statistical_forecast_smooths_history`, [spec](specs/manufacturing.md)) |
| 315 | Supply planning (heuristic, optimiser) | ERP | M7 | done | `manufacturing` (test `bl4651_supply_plan_min_lot`, [spec](specs/manufacturing.md)) |
| 316 | Inventory optimisation (multi-echelon) | ERP | M8 | done | `inventory` ([spec](specs/inventory.md)) — test inventory::bl4696_mechelon_tests::bl4696_echelon_reorder_point_composes_demand_and_safety |
| 317 | Response and supply (allocation, ATP) | ERP | M7 | done | `manufacturing` (test `bl4651_atp_confirms_and_shortfalls`, [spec](specs/manufacturing.md)) |
| 318 | Control tower (visibility, alerting) | Anlyt | M8 | done | sankasi-transport bl4671_control_tower (bl4671_control_tower_milestone_alerts, bl4671_control_tower_board_aggregates) |

## SAP — BW / Analytics

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 319 | Data warehousing (InfoProviders, cubes) | Anlyt | M5 | done | `analytics-store` `build_cube` / `bl4680_build_cube_maps_dimensions_and_measures` ([spec](specs/analytics-store.md)) |
| 320 | ETL / data transformation | Anlyt | M5 | done | `analytics-store` `apply_transformation` / `bl4680_transform_aggregate_groups_and_sums` ([spec](specs/analytics-store.md)) |
| 321 | BEx / Analysis queries | Anlyt | M5 | done | `analytics-store` `run_analysis_query` / `bl4680_analysis_query_aggregates_by_dimension` ([spec](specs/analytics-store.md)) |
| 322 | SAC stories and dashboards | Anlyt | M5 | done | `dashboards` `validate_story` / `bl4680_story_validates_a_well_formed_story` ([spec](specs/dashboards.md)) |
| 323 | Predictive analytics (smart predict) | Anlyt | M7 | done | `ai` `ml::bl4688_smart_predict_boosted_stumps_fit_seeded_response` |
| 324 | Planning and budgeting (SAC plan) | Anlyt | M6 | done | `dashboards` ([spec](specs/dashboards.md), tests `bl4647_budget_variance_pct_computes_correctly`, `bl4647_validate_budget_line_accepts_valid_record`) |
| 325 | Data federation (live connections) | Integ | M6 | done | `analytics-store` ([spec](specs/dashboards.md), test `bl4687_federation_plan_routes_and_pushes_down`) |

## SAP — Master Data Governance (MDG)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 326 | Material master governance | Core | M5 | done | `mdg` ([spec](specs/mdg.md)) (bl4667_governed_object_type_round_trip_and_key_fields) |
| 327 | Business partner governance | Core | M5 | done | `mdg` ([spec](specs/mdg.md)) (bl4667_validate_governed_record_requires_key_fields) |
| 328 | Finance master data governance | Core | M5 | done | `mdg` ([spec](specs/mdg.md)) (bl4667_finance_master_account_number_is_digits) |
| 329 | Data quality rules and checks | Core | M5 | done | `mdg` ([spec](specs/mdg.md)) (bl4667_data_quality_rules_evaluate_and_filter) |
| 330 | Workflow-based change requests | Core | M5 | done | `mdg` ([spec](specs/mdg.md)) (bl4667_change_request_routing_by_scope_and_finance) |
| 331 | Central master data distribution | Integ | M6 | done | `mdg` (test `bl4686_distribution_fans_out_to_active_recipients`, [spec](specs/mdg.md)) |

## SAP — GRC (Governance, Risk, Compliance)

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 332 | Access control (SoD analysis, user provisioning) | Sec | M6 | done | `grc_sod` ([spec](specs/grc-sod.md), tests `bl4667_provisioning_screened_against_preventive_sod`, `bl4667_provisioned_grant_active_only_between_grant_and_revoke`) |
| 333 | Process control (controls testing, remediation) | Sec | M7 | done | `grc_sod` ([spec](specs/grc-sod.md), tests `bl4652_validate_control_test_valid`, `bl4693_remediation_lifecycle`) |
| 334 | Risk management (risk assessment, heat maps) | Sec | M7 | done | `grc_sod` ([spec](specs/grc-sod.md), tests `bl4652_risk_score_and_heat_map`, `bl4652_validate_risk_assessment_empty_desc`) |
| 335 | Audit management (audit plans, findings) | Sec | M7 | done | `grc_sod` ([spec](specs/grc-sod.md), tests `bl4652_validate_audit_plan_valid`, `bl4693_finding_lifecycle_transitions`) |
| 336 | Regulatory compliance (SOX, GDPR frameworks) | Sec | M7 | done | `grc_sod` ([spec](specs/grc-sod.md), test `bl4693_sox_and_gdpr_frameworks_full_coverage`) |

## SAP — Treasury

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 337 | Cash management (cash position, forecasting) | ERP | M6 | done | `treasury` ([spec](specs/treasury.md), tests `bl4605_compute_cash_position_multiple`, `bl4605_compute_13_week_forecast_basic`) |
| 338 | Liquidity management (short-term planning) | ERP | M6 | done | `treasury` ([spec](specs/treasury.md), test `bl4605_compute_13_week_forecast_basic`) |
| 339 | Transaction manager (FX, money market, derivatives) | ERP | M7 | done | `treasury` ([spec](specs/treasury-suite.md), test `bl4652_compute_fx_forward_mtm_positive`) |
| 340 | Debt management (loans, bonds, interest) | ERP | M7 | done | `manufacturing` (test `bl4767_debt_instrument_interest_and_validation`, [spec](specs/manufacturing.md)) |
| 341 | Hedge accounting (effectiveness testing) | ERP | M8 | done | `ledger` (test `bl4654_effectiveness_test_within_threshold`, [spec](specs/ledger.md)) |
| 342 | Bank communication (host-to-host, SWIFT) | ERP | M7 | done | `manufacturing` (tests `bl4767_payment_instruction_validates_and_renders`, `bl4767_bank_file_batch_control_total`, [spec](specs/manufacturing.md)) |
| 343 | In-house cash (internal banking, netting) | ERP | M8 | done | `ledger` (test `bl4654_in_house_cash_daily_interest`, [spec](specs/ledger.md)) |

## SAP — Cross-Cutting / Basis

| # | Feature Area | Sankasi Engine | Milestone | Status | Crate/Spec |
|---|-------------|----------------|-----------|--------|------------|
| 344 | ABAP runtime → Rust/WASM sandbox | Core | M3 | done | `formula` ([spec](specs/formula-engine.md), tests `bl4829_abap_report_computes_and_writes`, `bl4829_abap_if_else_takes_the_right_branch`, `bl4829_abap_sandbox_enforces_the_step_limit`, `bl4829_abap_unknown_variable_rejected`) |
| 345 | IDoc / EDI integration | Integ | M5 | done | `formula` ([spec](specs/formula-engine.md), tests `bl4683_x12_850_parses_real_document`, `bl4683_x12_810_parses_real_document`, `bl4683_idoc_orders_parses_real_document`) |
| 346 | RFC / BAPI compatibility layer | Integ | M6 | done | `formula` ([spec](specs/formula-engine.md), tests `bl4687_bapi_call_executes_through_the_engine`, `bl4687_contract_validation_and_case_insensitive_lookup`, `bl4687_unknown_function_and_type_errors_return_e`) |
| 347 | SAP Fiori / UI5 → React UI kit | Core | M2 | done | `formula` ([spec](specs/formula-engine.md), tests `bl4829_ui5_view_compiles_to_kit_components`, `bl4829_ui5_view_rejects_unsupported_controls`, `bl4829_ui5_view_rejects_bad_aggregation`, `bl4829_ui5_non_view_rejected`) |
| 348 | Transport management → Git-based deploy | Core | M5 | done | `core` ([spec](specs/mdg.md), tests `bl4683_transport_plan_produces_per_object_commits`, `bl4683_transport_rejects_unreleased_or_invalid`) |
| 349 | Spool / print management | Core | M4 | done |  `core` ([spec](specs/mdg.md)) `core` bl4639_spool_job_valid_transitions, bl4639_spool_job_terminal_states |
| 350 | Background job scheduler (SM36/SM37 equivalent) | Core | M0 | done | `jobs` ([spec](specs/jobs), test `bl4774_scheduler_card_validates_and_schedules_next_run`, test `bl4774_scheduler_card_rejects_empty_fields_and_bad_cron`, test `bl4774_recurring_card_reenqueues_after_run_only_when_enabled`) |
| 351 | Authorisation concept (SU24, PFCG) | Sec | M0 | done | `grc_sod` ([spec](specs/grc-sod.md), test `bl4667_su24_proposal_round_trip_and_auto_assign`) |
| 352 | Client / tenant copy | Core | M4 | done | `core` ([spec](specs/mdg.md)) `core` bl4639_tenant_copy_validate_passes, bl4639_tenant_copy_terminal_states |
| 353 | System monitoring and health checks | Core | M4 | done | `core` ([spec](specs/mdg.md)) `core` bl4639_aggregate_health_all_healthy, bl4639_aggregate_health_unhealthy_overrides_all |
| 354 | Archive and document storage | Core | M5 | done | `core` ([spec](specs/bl4539-metadata-object-engine.md), test `bl4681_archive_purge_respects_retention_and_hold`) |
| 355 | Multi-language support (translation framework) | Core | M3 | done | `core` (tests `bl4639_resolve_translation_finds_match`, `bl4639_resolve_translation_skips_inactive`, [spec](specs/bl4539-metadata-object-engine.md)) |
| 356 | Country-specific localisation packs | Pack | M2 | done | `packs` ([spec](specs/us-country-pack.md)) (bl4536_manifests_have_required_fields, bl4536_us_manifest_values, bl4536_in_manifest_values) |
| 357 | Electronic invoicing (PEPPOL, GST e-invoice) | Pack | M4 | done | `packs` ([spec](specs/us-country-pack.md)) (bl4678_peppol_invoice_builds_ubl, bl4678_peppol_rejects_bad_participant_ids_and_empty_lines) |
| 358 | Banking formats (SEPA, NACHA, ISO 20022) | Pack | M4 | done | `packs` ([spec](specs/us-country-pack.md)) (bl4678_iban_and_bic_validation, bl4678_sepa_pain001_builds_and_rejects_bad_input; NACHA: bl4579_nacha_format) |
| 359 | Tax engine integration (Avalara, Vertex hooks) | Pack | M4 | done | `packs` ([spec](specs/us-country-pack.md)) (bl4678_vendor_adapters_drive_the_us_tax_engine) |
| 360 | Statutory reporting (country-specific filings) | Pack | M6 | done | `packs` ([spec](specs/us-country-pack.md)) (bl4687_us1099_file_filters_and_totals, bl4687_gstr1_summary_aggregates_and_renders) |

---

**Total rows: 360** (Salesforce: 185, SAP: 175)
**Last updated:** 6 Dec 2026 by BL4675
**Review status:** audited against code and tests
