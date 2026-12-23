-- Files the attachments directory may hold without an attachment row, listed before they are
-- written or orphaned.
CREATE TABLE pending_blobs (
    sha256 TEXT PRIMARY KEY CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*')
) STRICT;
