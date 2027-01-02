# Model Base URLs

For Anthropic, the default Base URL is `https://api.anthropic.com`. You may
also enter a Base URL ending in `/v1`, such as `https://api.anthropic.com/v1`.
Both send requests to `/v1/messages`. For a proxy prefix,
`https://example.com/custom` and `https://example.com/custom/v1` both send
requests to `/custom/v1/messages`. Only a final `/v1` path segment is treated
as the API version; other path segments (including percent-encoded segments
such as `%2F` and internal empty segments like `/proxy//nested`) are preserved.

Because the official Anthropic SDK strips all trailing slashes from its base
URL, paths with empty trailing segments—such as `https://example.com/proxy//`,
`https://example.com/proxy//v1`, or `https://example.com//v1`—cannot be
represented without silently rewriting the path and are rejected. Remove the
extra slash before saving.

Base URLs must still satisfy the application's URL and transport restrictions.
