param([string]$WavePath = '')
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
try {
    Add-Type -AssemblyName System.Speech
    Add-Type -ReferencedAssemblies ([System.Speech.Recognition.SpeechRecognitionEngine].Assembly.Location) -TypeDefinition @'
using System;
using System.Globalization;
using System.Speech.Recognition;
public static class PulseDictation {
    public static void Run(string wavePath) {
        var recognizers = SpeechRecognitionEngine.InstalledRecognizers();
        if (recognizers.Count == 0) throw new Exception("No Windows desktop dictation recognizer is installed.");
        var info = recognizers[0];
        foreach (var r in recognizers) if (r.Culture.Name == "en-US") { info = r; break; }
        using (var engine = new SpeechRecognitionEngine(info)) {
            engine.LoadGrammar(new DictationGrammar());
            if (String.IsNullOrEmpty(wavePath)) engine.SetInputToDefaultAudioDevice();
            else engine.SetInputToWaveFile(wavePath);
            engine.InitialSilenceTimeout = TimeSpan.FromSeconds(15);
            engine.BabbleTimeout = TimeSpan.FromSeconds(20);
            engine.EndSilenceTimeout = TimeSpan.FromMilliseconds(900);
            long startedAt = 0;
            long lastLevelAt = 0;
            engine.AudioLevelUpdated += (sender, args) => {
                long at = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
                if (at - lastLevelAt < 80) return;
                lastLevelAt = at;
                Console.WriteLine("{\"type\":\"audio_level\",\"level\":" + args.AudioLevel + "}"); Console.Out.Flush();
            };
            engine.SpeechDetected += (sender, args) => {
                startedAt = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
                Console.WriteLine("{\"type\":\"speech_started\",\"started_at_ms\":" + startedAt + "}"); Console.Out.Flush();
            };
            Console.WriteLine("{\"type\":\"ready\"}"); Console.Out.Flush();
            while (true) {
                var result = engine.Recognize(TimeSpan.FromSeconds(20));
                if (result == null || String.IsNullOrWhiteSpace(result.Text)) {
                    Console.WriteLine("{\"type\":\"speech_finished\"}"); Console.Out.Flush();
                    if (!String.IsNullOrEmpty(wavePath)) break; continue;
                }
                var endedAt = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
                if (startedAt == 0) startedAt = endedAt;
                var text = result.Text.Replace("\\", "\\\\").Replace("\"", "\\\"").Replace("\r", " ").Replace("\n", " ");
                Console.WriteLine("{\"type\":\"speech\",\"text\":\"" + text + "\",\"confidence\":" + result.Confidence.ToString(CultureInfo.InvariantCulture) + ",\"started_at_ms\":" + startedAt + ",\"ended_at_ms\":" + endedAt + "}");
                startedAt = 0;
                Console.Out.Flush();
                if (!String.IsNullOrEmpty(wavePath)) break;
            }
        }
    }
}
'@
    [PulseDictation]::Run($WavePath)
} catch {
    @{type='error';message=$_.Exception.Message} | ConvertTo-Json -Compress
    exit 1
}
