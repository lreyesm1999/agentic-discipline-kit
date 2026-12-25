# Route topology and URL state

Map route groups to durable product surfaces such as public, account, dashboard, or administration only when audience, layout, authorization, or rendering behavior differs. Read every parent layout before adding a top-level group. Scope loading, error, and not-found boundaries to the smallest surface that can recover independently.

Put shareable, bookmarkable, navigation-relevant state such as search, filters, pagination, tabs, and selected records in validated URL parameters. Keep transient presentation state local. Avoid maintaining the same state in both the URL and a client store.

Verify direct navigation, client navigation, refresh, back/forward behavior, invalid parameters, authorization changes, and preserved state across the affected layouts.
