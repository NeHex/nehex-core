\set ON_ERROR_STOP on

DO $$
BEGIN
    IF current_database() NOT ILIKE '%test%' THEN
        RAISE EXCEPTION 'Refusing to load performance fixtures into database %', current_database();
    END IF;
END $$;

CREATE TEMP TABLE fixture_size(name TEXT PRIMARY KEY, articles INTEGER, comments_per_article INTEGER);
INSERT INTO fixture_size VALUES
    ('small', 100, 5),
    ('medium', 10000, 10),
    ('large', 100000, 20);
CREATE TEMP TABLE fixture_selection(name TEXT NOT NULL);
INSERT INTO fixture_selection VALUES (:'fixture');

DO $$
DECLARE
    selected TEXT := (SELECT name FROM fixture_selection LIMIT 1);
    article_count INTEGER;
    comments_per_article INTEGER;
BEGIN
    IF selected = 'clean' THEN
        DELETE FROM comment WHERE nickname = 'NeHex Performance Fixture';
        DELETE FROM article WHERE class = 'performance-fixture';
        RETURN;
    END IF;
    SELECT articles, fixture_size.comments_per_article
      INTO article_count, comments_per_article
      FROM fixture_size WHERE name = selected;
    IF article_count IS NULL THEN
        RAISE EXCEPTION 'Unknown fixture %, expected small, medium, large, or clean', selected;
    END IF;

    DELETE FROM comment WHERE nickname = 'NeHex Performance Fixture';
    DELETE FROM article WHERE class = 'performance-fixture';

    INSERT INTO article (title, class, read, like_count, create_time, "lastEditTime", tag, top, status, content)
    SELECT
        format('Performance article %s', item),
        'performance-fixture',
        item % 10000,
        item % 500,
        CURRENT_TIMESTAMP - make_interval(secs => item),
        CURRENT_TIMESTAMP - make_interval(secs => item / 2),
        'performance,fixture',
        CASE WHEN item % 1000 = 0 THEN 1 ELSE 0 END,
        1,
        repeat('Fixture content ', 20)
    FROM generate_series(1, article_count) AS item;

    INSERT INTO comment (parent_id, target_type, target_id, content, nickname, status, create_time, update_time)
    SELECT
        0,
        'article',
        article.id,
        format('Fixture comment %s', comment_no),
        'NeHex Performance Fixture',
        1,
        article.create_time + make_interval(secs => comment_no),
        article.create_time + make_interval(secs => comment_no)
    FROM article
    CROSS JOIN generate_series(1, comments_per_article) AS comment_no
    WHERE article.class = 'performance-fixture';

    ANALYZE article;
    ANALYZE comment;
END $$;
