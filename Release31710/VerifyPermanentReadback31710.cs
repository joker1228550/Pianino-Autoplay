using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using Tower_Unite_Instrument_Autoplayer.Core.Updates;

// The exact published 3.17.9 UpdateClient performs both HTTP requests. This
// probe reads ZIP entries only; it never runs application/updater entrypoints,
// stages an installation, writes a profile, acknowledges health, or rolls back.
internal static class VerifyPermanentReadback31710
{
    private const string App = "Tower Unite Instrument Autoplayer.exe";
    private const string OriginalAppSha = "e9a3b7295301e9585d70a5dbd2f9fbd4012f570624e78c23b938261777ad4d64";
    private const string ChannelSha = "0a6350b29a44c6885c5c59aaf215a2fcbc0c361e5148a6d3b604eb4705cf6bc9";
    private const string Fingerprint = "dd56b1f18b9f81edcf45b9b2268058f4ec5c64fb85bd9359499f4ec05a4b79de";
    private const string FeedUrl = "https://drive.google.com/uc?export=download&id=10koSxg68qmzfcyArJFM3Q4iw6K9b8unb";
    private static readonly List<object> Checks = new List<object>();

    private static int Main(string[] args)
    {
        if (args.Length != 6) return 2;
        string feedPath = Path.GetFullPath(args[0]), expectedFeedSha = args[1], expectedPackageSha = args[2], expectedAppSha = args[3];
        string downloads = Path.GetFullPath(args[4]), output = Path.GetFullPath(args[5]);
        if (Directory.Exists(downloads) || File.Exists(downloads) || File.Exists(output)) return 2;
        var record = new Dictionary<string, object> {
            { "schema", "pianino-native-permanent-readback31710-v1" }, { "passed", false },
            { "native_windows", Environment.OSVersion.Platform == PlatformID.Win32NT && Type.GetType("Mono.Runtime") == null },
            { "original_client_version", typeof(UpdateClient).Assembly.GetName().Version.ToString() },
            { "original_client_sha256", Hash(typeof(UpdateClient).Assembly.Location) },
            { "driver_sha256", Hash(Assembly.GetExecutingAssembly().Location) },
            { "anonymous", false }, { "signature_verified", false }, { "update_available", false },
            { "package_download_verified", false }, { "all_package_members_verified", false },
            { "original_client_unchanged", false }, { "checks", Checks },
            { "installation_executed", false }, { "rollback_executed", false },
            { "application_entrypoint_executed", false }, { "updater_entrypoint_executed", false }
        };
        try
        {
            Check("exact_original_native_client", (bool)record["native_windows"]
                && (string)record["original_client_version"] == "3.17.9.0"
                && (string)record["original_client_sha256"] == OriginalAppSha);
            string baseline = Path.GetDirectoryName(typeof(UpdateClient).Assembly.Location);
            var channel = AutomaticUpdateSettings.CreateOfficial(AutomaticUpdateMode.Automatic);
            Check("unchanged_original_official_channel_and_key", Hash(Path.Combine(baseline, "update-channel.json")) == ChannelSha
                && channel.IsOfficialChannel && channel.GetFeedUrl() == FeedUrl && UpdateTrust.Fingerprint(channel.PublicKeyXml) == Fingerprint
                && string.IsNullOrEmpty(channel.GoogleDriveApiKey) && string.IsNullOrEmpty(channel.GoogleDriveResourceKey));
            record["anonymous"] = true;
            var publicCopy = UpdatePackageService.ReadJsonFile<SignedUpdateFeed>(feedPath);
            Check("exact_anonymous_permanent_feed_bytes", Hash(feedPath) == expectedFeedSha);
            // No injected handler or credentials: the original production HTTP
            // path creates its own anonymous client with cookies disabled.
            var received = UpdateClient.CheckSignedAsync(channel, CancellationToken.None).GetAwaiter().GetResult();
            var feed = UpdateTrust.Verify(received, channel.PublicKeyXml);
            Check("original_transport_accepts_published_signature", received.SchemaVersion == publicCopy.SchemaVersion
                && received.Algorithm == publicCopy.Algorithm && received.Payload == publicCopy.Payload
                && received.Signature == publicCopy.Signature && feed.Version == "3.17.10.0" && feed.Sha256 == expectedPackageSha);
            record["signature_verified"] = true;
            Check("original_client_detects_new_version", UpdatePackageService.ParseVersion(feed.Version)
                > UpdatePackageService.ParseVersion(typeof(UpdateClient).Assembly.GetName().Version.ToString()));
            record["update_available"] = true;
            string path = UpdateClient.DownloadAsync(feed, downloads, CancellationToken.None).GetAwaiter().GetResult();
            UpdateStartup.VerifyPackage(path, feed);
            Check("original_transport_downloads_exact_published_zip", Hash(path) == expectedPackageSha
                && new FileInfo(path).Length == feed.Length && UpdateDownloadCache.Contains(downloads, path)
                && UpdateDownloadCache.IsOwnedFileName(Path.GetFileName(path)));
            record["package_download_verified"] = true;
            using (var stream = File.OpenRead(path))
            using (var archive = new ZipArchive(stream, ZipArchiveMode.Read))
            {
                Require(archive.Entries.Count == 25 && archive.Entries.Select(e => e.FullName).Distinct(StringComparer.OrdinalIgnoreCase).Count() == 25,
                    "Exact published update members are missing or duplicated.");
                var manifestEntry = archive.Entries.Single(item => item.FullName == "update-manifest.json");
                Require(manifestEntry.Length <= 1048576, "Manifest is too large.");
                byte[] manifestBytes;
                using (var bytes = manifestEntry.Open()) using (var buffer = new MemoryStream())
                { bytes.CopyTo(buffer); manifestBytes = buffer.ToArray(); }
                var manifest = UpdatePackageService.ReadJson<UpdatePackageManifest>(manifestBytes);
                UpdatePackageService.ValidateManifest(manifest);
                Require(manifest.Version == "3.17.10.0" && manifest.EntryPoint == App && manifest.Files.Count == 24,
                    "Published manifest identifies another release.");
                long total = 0;
                foreach (var item in manifest.Files)
                {
                    var entry = archive.Entries.Single(e => e.FullName == "App/" + item.Path);
                    total += entry.Length;
                    Require(entry.Length == item.Length && entry.Length <= 64L * 1024 * 1024 && total <= 160L * 1024 * 1024,
                        "Published member exceeds its exact bounds.");
                    using (var bytes = entry.Open()) Require(Hash(bytes) == item.Sha256, "Published member digest differs.");
                }
                Check("published_zip_binds_all_candidate_files", manifest.Files.Single(item => item.Path == App).Sha256 == expectedAppSha
                    && manifest.Files.Single(item => item.Path == "update-channel.json").Sha256 == ChannelSha);
            }
            record["all_package_members_verified"] = true;
            Check("original_client_and_public_feed_unchanged", Hash(typeof(UpdateClient).Assembly.Location) == OriginalAppSha
                && Hash(Path.Combine(baseline, "update-channel.json")) == ChannelSha && Hash(feedPath) == expectedFeedSha);
            record["original_client_unchanged"] = true;
            record["passed"] = true;
        }
        catch (Exception error)
        {
            // This report and stdout remain private. Even here omit paths, URL
            // redirect tokens and full exception text from transport failures.
            record["error_type"] = error.GetType().FullName;
            Console.Error.WriteLine("PERMANENT_READBACK_FAILED");
        }
        finally
        {
            File.WriteAllText(output, new JavaScriptSerializer { MaxJsonLength = 4194304 }.Serialize(record) + "\n", new UTF8Encoding(false));
        }
        return (bool)record["passed"] ? 0 : 1;
    }

    private static void Check(string name, bool condition)
    { Checks.Add(new { name, passed = condition }); Require(condition, name); }
    private static void Require(bool condition, string message)
    { if (!condition) throw new InvalidDataException(message); }
    private static string Hash(string path) { using (var stream = File.OpenRead(path)) return Hash(stream); }
    private static string Hash(Stream stream)
    { using (var hash = SHA256.Create()) return BitConverter.ToString(hash.ComputeHash(stream)).Replace("-", "").ToLowerInvariant(); }
}

