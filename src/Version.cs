using System.Reflection;

// Change this number and push to main: once the tests pass, GitHub publishes the release
// and running copies of VantixDelay update themselves.
[assembly: AssemblyVersion(VantixDelay.App.Version + ".0")]
[assembly: AssemblyFileVersion(VantixDelay.App.Version + ".0")]

namespace VantixDelay
{
    static class App
    {
        public const string Version = "1.2.14";
        /// <summary>What OBS sends when the real key is saved in VantixDelay. Not a secret: only this PC can connect.</summary>
        public const string LocalKey = "vantixdelay-local-key";
        /// <summary>The same from when the app was called LightDelay; it is still saved in people's OBS.</summary>
        public const string OldLocalKey = "lightdelay-local-key";
        public const string Designer = "https://www.vantixfps.pl";
        public const string Repo = "https://github.com/kl0xzewiakk/VantixDelay";
    }
}
