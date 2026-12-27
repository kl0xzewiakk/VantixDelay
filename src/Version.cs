using System.Reflection;

// Change this number and push to main: once the tests pass, GitHub publishes the release
// and running copies of LightDelay update themselves.
[assembly: AssemblyVersion(LightDelay.App.Version + ".0")]
[assembly: AssemblyFileVersion(LightDelay.App.Version + ".0")]

namespace LightDelay
{
    static class App
    {
        public const string Version = "1.2.2";
        /// <summary>What OBS sends when the real key is saved in LightDelay. Not a secret: only this PC can connect.</summary>
        public const string LocalKey = "lightdelay-local-key";
        public const string Designer = "https://www.vantixfps.pl";
        public const string Repo = "https://github.com/kl0xzewiakk/LightDelay";
    }
}
