-- Totals of the apps' daily usage marks. Nothing here belongs to a device, an address or an account.
CREATE TABLE usage_counts (
    day date NOT NULL,
    platform text NOT NULL,
    measure text NOT NULL,
    -- The app's version, or the Monday of the week of installation.
    label text NOT NULL DEFAULT '',
    count bigint NOT NULL,
    PRIMARY KEY (day, platform, measure, label)
);
