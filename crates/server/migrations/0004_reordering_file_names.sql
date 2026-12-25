-- File names can no longer hold the characters U+202A to U+202E and U+2066 to U+2069. In stored
-- names each becomes U+FFFD, the replacement character.
UPDATE attachments SET filename =
    replace(replace(replace(replace(replace(replace(replace(replace(replace(filename,
        char(0x202A), char(0xFFFD)),
        char(0x202B), char(0xFFFD)),
        char(0x202C), char(0xFFFD)),
        char(0x202D), char(0xFFFD)),
        char(0x202E), char(0xFFFD)),
        char(0x2066), char(0xFFFD)),
        char(0x2067), char(0xFFFD)),
        char(0x2068), char(0xFFFD)),
        char(0x2069), char(0xFFFD));
