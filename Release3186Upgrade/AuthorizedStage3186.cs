using System;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Security.Cryptography;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

// Test-driver transport only: the existing UpdateClient handler seam, real Drive HTTPS media,
// no change to the original client, updater, signed descriptor, trusted key or TLS validation.
internal sealed class AuthorizedStage3186
{
    internal const string FeedSha = "ecce3d33a9944d7be33e6dc4dac20eb89bbbd022e1a157d4d6d9e8513b974bd4";
    internal const string PackageSha = "ee267cef2ea5e737add5daae5fabcef9127b200fcd749799e5ada724a7a7abea";
    private const int FeedLength = 3010;
    internal const int PackageLength = 24966157;
    private const string TokenVariable = "PIANINO_STAGE_TOKEN", FeedVariable = "PIANINO_STAGE_FEED", PackageVariable = "PIANINO_STAGE_UPDATE";
    private string token;
    private readonly string feedId, packageId;
    internal int FeedReads { get; private set; }
    internal int PackageReads { get; private set; }
    internal int LastHttpStatus { get; private set; }
    internal string FeedUrl { get { return PublicUrl(feedId); } }
    internal string PackageUrl { get { return PublicUrl(packageId); } }

    private AuthorizedStage3186(string value, string feed, string package)
    {
        if (String.IsNullOrEmpty(value) || value.Length < 20 || value.Length > 8192 ||
            !Regex.IsMatch(value, @"\A[A-Za-z0-9._~+/=\-]+\z") || !ValidId(feed) || !ValidId(package) || feed == package)
            throw new InvalidDataException("PRIVATE_STAGE_AUTHORIZATION_INVALID");
        token = value; feedId = feed; packageId = package;
    }
    private static bool ValidId(string id) { return id != null && Regex.IsMatch(id, @"\A[A-Za-z0-9_-]{10,256}\z"); }
    private static string PublicUrl(string id) { return "https://drive.google.com/uc?export=download&id=" + id; }
    internal static AuthorizedStage3186 CaptureAndClear()
    {
        string value = Environment.GetEnvironmentVariable(TokenVariable);
        string feed = Environment.GetEnvironmentVariable(FeedVariable);
        string package = Environment.GetEnvironmentVariable(PackageVariable);
        Environment.SetEnvironmentVariable(TokenVariable, null);
        Environment.SetEnvironmentVariable(FeedVariable, null);
        Environment.SetEnvironmentVariable(PackageVariable, null);
        return new AuthorizedStage3186(value, feed, package);
    }
    internal bool EnvironmentCleared
    {
        get { return Environment.GetEnvironmentVariable(TokenVariable) == null &&
            Environment.GetEnvironmentVariable(FeedVariable) == null &&
            Environment.GetEnvironmentVariable(PackageVariable) == null; }
    }
    internal HttpMessageHandler NewFeedHandler() { return new MediaHandler(this, true); }
    internal HttpMessageHandler NewPackageHandler() { return new MediaHandler(this, false); }
    internal void ForgetToken() { token = null; }

    private sealed class MediaHandler : HttpMessageHandler
    {
        private readonly AuthorizedStage3186 owner;
        private readonly bool descriptor;
        private readonly HttpClient upstream;
        internal MediaHandler(AuthorizedStage3186 owner, bool descriptor)
        {
            this.owner = owner; this.descriptor = descriptor;
            upstream = new HttpClient(new HttpClientHandler {
                AllowAutoRedirect = false, UseCookies = false, AutomaticDecompression = DecompressionMethods.None
            }, true) { Timeout = System.Threading.Timeout.InfiniteTimeSpan };
        }
        protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            string id = descriptor ? owner.feedId : owner.packageId;
            int length = descriptor ? FeedLength : PackageLength;
            if (request == null || request.Method != HttpMethod.Get || request.RequestUri == null ||
                !String.Equals(request.RequestUri.AbsoluteUri, PublicUrl(id), StringComparison.Ordinal) || String.IsNullOrEmpty(owner.token))
                throw new InvalidDataException("PRIVATE_STAGE_REQUEST_OUTSIDE_ALLOWLIST");
            // Only exact staged requests can reach the authorized API; no bearer is forwarded to redirects.
            using (var authenticated = new HttpRequestMessage(HttpMethod.Get,
                "https://www.googleapis.com/drive/v3/files/" + id + "?alt=media&supportsAllDrives=true"))
            {
                authenticated.Headers.Authorization = new AuthenticationHeaderValue("Bearer", owner.token);
                authenticated.Headers.UserAgent.ParseAdd("PianinoStudio-PrivateAcceptance/3.18.6");
                authenticated.Headers.CacheControl = new CacheControlHeaderValue { NoCache = true, MaxAge = TimeSpan.Zero };
                HttpResponseMessage response = await upstream.SendAsync(authenticated,
                    HttpCompletionOption.ResponseHeadersRead, cancellationToken).ConfigureAwait(false);
                owner.LastHttpStatus = (int)response.StatusCode;
                if (response.StatusCode != HttpStatusCode.OK)
                {
                    response.Dispose(); throw new HttpRequestException("PRIVATE_STAGE_HTTP_" + owner.LastHttpStatus);
                }
                if (response.Content == null || (response.Content.Headers.ContentLength.HasValue &&
                    response.Content.Headers.ContentLength.Value != length) ||
                    (response.Content.Headers.ContentType != null && response.Content.Headers.ContentType.MediaType != null &&
                     response.Content.Headers.ContentType.MediaType.IndexOf("html", StringComparison.OrdinalIgnoreCase) >= 0))
                {
                    response.Dispose(); throw new InvalidDataException("PRIVATE_STAGE_MEDIA_IDENTITY");
                }
                if (!descriptor)
                {
                    owner.PackageReads++;
                    // Stream the actual remote response into the unchanged native CopyVerifiedAsync.
                    return response;
                }
                using (response)
                using (var input = await response.Content.ReadAsStreamAsync().ConfigureAwait(false))
                using (var buffer = new MemoryStream(FeedLength))
                {
                    byte[] bytes = new byte[4096]; int count;
                    while ((count = await input.ReadAsync(bytes, 0, bytes.Length, cancellationToken).ConfigureAwait(false)) > 0)
                    {
                        if (buffer.Length + count > FeedLength) throw new InvalidDataException("PRIVATE_STAGE_FEED_LENGTH");
                        buffer.Write(bytes, 0, count);
                    }
                    bytes = buffer.ToArray();
                    using (var sha = SHA256.Create())
                        if (bytes.Length != FeedLength || !String.Equals(
                            BitConverter.ToString(sha.ComputeHash(bytes)).Replace("-", ""), FeedSha, StringComparison.OrdinalIgnoreCase))
                            throw new InvalidDataException("PRIVATE_STAGE_FEED_SHA256");
                    owner.FeedReads++;
                    var exact = new HttpResponseMessage(HttpStatusCode.OK) { Content = new ByteArrayContent(bytes) };
                    exact.Content.Headers.ContentType = new MediaTypeHeaderValue("application/json");
                    return exact;
                }
            }
        }
        protected override void Dispose(bool disposing)
        {
            if (disposing) upstream.Dispose();
            base.Dispose(disposing);
        }
    }
}
