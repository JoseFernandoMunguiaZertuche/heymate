using System;
using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Net.Http;
using System.Threading.Tasks;

// Only the installed preview owns a server. Developer builds can use an existing one.
sealed class LocalRuntime : IDisposable {
    public static readonly string Home = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "HeyMate", "Models");
    public const string Alias = "qwen2.5:0.5b";
    public const string Model = "qwen2.5-0.5b-instruct";
    Process server;
    public bool Accelerated { get; private set; }
    public bool Running { get { return server != null && !server.HasExited; } }
    bool disposed;

    public async Task Start(string directory) {
        if (disposed) throw new ObjectDisposedException("LocalRuntime");
        StopServer();
        Accelerated = false;
        if (File.Exists(Path.Combine(directory, "mullama-vulkan.exe")) &&
            File.Exists(Path.Combine(Environment.SystemDirectory, "vulkan-1.dll"))) {
            try {
                await StartEngine(directory, true);
                Accelerated = true;
                return;
            } catch (Exception) {
                StopServer();
                if (disposed) throw;
            }
        }
        await StartEngine(directory, false);
    }

    async Task StartEngine(string directory, bool gpu) {
        var probe = new TcpListener(IPAddress.Loopback, 0);
        probe.Start();
        int port = ((IPEndPoint)probe.LocalEndpoint).Port;
        probe.Stop();
        string key = Guid.NewGuid().ToString("N");
        var start = new ProcessStartInfo(Path.Combine(directory, gpu ? "mullama-vulkan.exe" : "mullama.exe"),
            "serve --model " + Alias + " --no-ipc --no-ui --http-addr 127.0.0.1 --http-port " + port +
            " --context-pool-size 1 --threads 4 --exit-on-load-error --require-api-key" +
            (gpu ? " --gpu-layers 99" : "")) {
            UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardOutput = true, RedirectStandardError = true
        };
        start.EnvironmentVariables["MULLAMA_HOME"] = Home;
        start.EnvironmentVariables["MULLAMA_API_KEY"] = key;
        server = Process.Start(start);
        server.BeginOutputReadLine();
        server.BeginErrorReadLine();
        var clock = Stopwatch.StartNew();
        using (var client = new HttpClient(new HttpClientHandler { UseProxy = false, AllowAutoRedirect = false })) {
            client.Timeout = TimeSpan.FromSeconds(3);
            client.DefaultRequestHeaders.Authorization = new System.Net.Http.Headers.AuthenticationHeaderValue("Bearer", key);
            while (clock.Elapsed < TimeSpan.FromSeconds(45)) {
                if (disposed) throw new OperationCanceledException();
                if (!Running) throw new Exception("Local model failed to start. Run HeyMate Setup to repair it.");
                try {
                    var body = await client.GetStringAsync("http://127.0.0.1:" + port + "/v1/models");
                    if (!disposed && Running && body.Contains(Model)) {
                        Environment.SetEnvironmentVariable("HEYMATE_MULLAMA_PORT", port.ToString());
                        Environment.SetEnvironmentVariable("HEYMATE_MULLAMA_MODEL", Model);
                        Environment.SetEnvironmentVariable("HEYMATE_SESSION_KEY", key);
                        return;
                    }
                } catch (HttpRequestException) { }
                catch (TaskCanceledException) { }
                await Task.Delay(200);
            }
        }
        throw new TimeoutException("Local model startup timed out.");
    }

    public void Dispose() {
        disposed = true;
        StopServer();
    }

    void StopServer() {
        if (server == null) return;
        try {
            if (!server.HasExited) server.Kill();
            server.WaitForExit(3000);
        }
        catch (InvalidOperationException) { }
        server.Dispose();
        server = null;
    }
}
