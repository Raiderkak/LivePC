// LIVEPC sensor helper.
// Reads hardware sensors with LibreHardwareMonitorLib (MPL-2.0) and per-process CPU / RAM / GPU usage,
// and prints them to stdout as simple text frames, one per second:
//   S|<hardwareType>|<hardwareName>|<sensorType>|<sensorName>|<value>
//   P|<processName>|<cpu%>|<ramMB>|<gpu%>
//   G|<total gpu 3D %>
//   END
// CPU temperatures need the signed PawnIO driver (installed separately); without it they are simply missing.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using LibreHardwareMonitor.Hardware;

namespace LivePcSensors
{
    internal class UpdateVisitor : IVisitor
    {
        public void VisitComputer(IComputer computer) { computer.Traverse(this); }
        public void VisitHardware(IHardware hardware)
        {
            hardware.Update();
            foreach (IHardware sub in hardware.SubHardware) sub.Accept(this);
        }
        public void VisitSensor(ISensor sensor) { }
        public void VisitParameter(IParameter parameter) { }
    }

    internal class ProcSampler
    {
        private readonly Dictionary<int, TimeSpan> _prev = new Dictionary<int, TimeSpan>();
        private DateTime _prevTime = DateTime.MinValue;
        private readonly int _cores = Environment.ProcessorCount;

        public void Sample(Dictionary<int, double> gpuByPid, StringBuilder sb)
        {
            DateTime now = DateTime.UtcNow;
            double wall = _prevTime == DateTime.MinValue ? 0 : (now - _prevTime).TotalSeconds;
            var cur = new Dictionary<int, TimeSpan>();
            var agg = new Dictionary<string, double[]>(StringComparer.OrdinalIgnoreCase); // cpu, ram MB, gpu

            foreach (Process p in Process.GetProcesses())
            {
                try
                {
                    int pid = p.Id;
                    if (pid == 0) continue; // System Idle Process
                    string name = p.ProcessName;
                    double cpu = 0;
                    try
                    {
                        TimeSpan t = p.TotalProcessorTime;
                        cur[pid] = t;
                        TimeSpan pt;
                        if (wall > 0 && _prev.TryGetValue(pid, out pt))
                            cpu = (t - pt).TotalSeconds / wall / _cores * 100.0;
                    }
                    catch { }
                    double ram = 0;
                    try { ram = p.WorkingSet64 / 1048576.0; } catch { }
                    double g = 0;
                    if (gpuByPid != null) gpuByPid.TryGetValue(pid, out g);

                    double[] a;
                    if (!agg.TryGetValue(name, out a)) { a = new double[3]; agg[name] = a; }
                    a[0] += cpu; a[1] += ram; a[2] += g;
                }
                catch { }
                finally { p.Dispose(); }
            }

            _prev.Clear();
            foreach (var kv in cur) _prev[kv.Key] = kv.Value;
            _prevTime = now;

            // union of the top consumers for each metric, so every "Top" list is complete
            var keep = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var kv in agg.OrderByDescending(k => k.Value[0]).Take(25)) keep.Add(kv.Key);
            foreach (var kv in agg.OrderByDescending(k => k.Value[1]).Take(25)) keep.Add(kv.Key);
            foreach (var kv in agg.OrderByDescending(k => k.Value[2]).Take(15)) keep.Add(kv.Key);

            foreach (string name in keep)
            {
                double[] a = agg[name];
                sb.Append("P|").Append(Program.Clean(name))
                  .Append('|').Append(Program.F(Math.Min(a[0], 100)))
                  .Append('|').Append(Program.F(a[1]))
                  .Append('|').Append(Program.F(Math.Min(a[2], 100)))
                  .Append('\n');
            }
        }
    }

    internal class GpuProcSampler
    {
        private PerformanceCounterCategory _cat;
        private Dictionary<string, CounterSample> _prev = new Dictionary<string, CounterSample>();
        private bool _failed;
        private static readonly Regex PidRe = new Regex(@"pid_(\d+)_", RegexOptions.Compiled);
        private static readonly Regex LuidRe = new Regex(@"luid_(0x[0-9A-Fa-f]+_0x[0-9A-Fa-f]+)_phys", RegexOptions.Compiled);

        public void Sample(out Dictionary<int, double> byPid, out double total)
        {
            byPid = new Dictionary<int, double>();
            total = -1;
            if (_failed) return;
            try
            {
                if (_cat == null) _cat = new PerformanceCounterCategory("GPU Engine");
                InstanceDataCollectionCollection data = _cat.ReadCategory();
                if (!data.Contains("Utilization Percentage")) { _failed = true; return; }
                InstanceDataCollection col = data["Utilization Percentage"];

                var cur = new Dictionary<string, CounterSample>();
                var perLuid = new Dictionary<string, double>();
                foreach (InstanceData d in col.Values)
                {
                    string inst = d.InstanceName;
                    cur[inst] = d.Sample;
                    if (inst.IndexOf("engtype_3D", StringComparison.OrdinalIgnoreCase) < 0) continue;
                    CounterSample prev;
                    if (!_prev.TryGetValue(inst, out prev)) continue;
                    double v = CounterSample.Calculate(prev, d.Sample);
                    if (double.IsNaN(v) || v < 0) continue;

                    Match m = PidRe.Match(inst);
                    if (m.Success)
                    {
                        int pid = int.Parse(m.Groups[1].Value);
                        double old;
                        byPid.TryGetValue(pid, out old);
                        byPid[pid] = old + v;
                    }
                    Match lm = LuidRe.Match(inst);
                    string key = lm.Success ? lm.Groups[1].Value : "x";
                    double ol;
                    perLuid.TryGetValue(key, out ol);
                    perLuid[key] = ol + v;
                }
                _prev = cur;
                if (perLuid.Count > 0) total = Math.Min(100, perLuid.Values.Max());
            }
            catch { _failed = true; }
        }
    }

    internal static class Program
    {
        private static readonly CultureInfo Inv = CultureInfo.InvariantCulture;
        private static int _parentPid;

        internal static string Clean(string s)
        {
            return (s ?? "").Replace("|", "/").Replace("\r", " ").Replace("\n", " ").Trim();
        }

        internal static string F(double v) { return v.ToString("0.##", Inv); }

        private static bool ParentGone()
        {
            if (_parentPid <= 0) return false;
            try { return Process.GetProcessById(_parentPid).HasExited; }
            catch (ArgumentException) { return true; }
            catch { return false; }
        }

        private static void Dump(IHardware hw, StringBuilder sb)
        {
            foreach (ISensor s in hw.Sensors)
            {
                if (!s.Value.HasValue) continue;
                float v = s.Value.Value;
                if (float.IsNaN(v) || float.IsInfinity(v)) continue;
                sb.Append("S|").Append(hw.HardwareType.ToString())
                  .Append('|').Append(Clean(hw.Name))
                  .Append('|').Append(s.SensorType.ToString())
                  .Append('|').Append(Clean(s.Name))
                  .Append('|').Append(F(v)).Append('\n');
            }
            foreach (IHardware sub in hw.SubHardware) Dump(sub, sb);
        }

        private static int Main(string[] args)
        {
            Console.OutputEncoding = new UTF8Encoding(false);
            for (int i = 0; i < args.Length - 1; i++)
                if (args[i] == "--parent") int.TryParse(args[i + 1], out _parentPid);

            var computer = new Computer
            {
                IsCpuEnabled = true,
                IsGpuEnabled = true,
                IsMemoryEnabled = true,
                IsMotherboardEnabled = true,
                IsStorageEnabled = true,
                IsControllerEnabled = true
            };
            try { computer.Open(); }
            catch (Exception e) { Console.WriteLine("ERR|" + Clean(e.Message)); }

            var visitor = new UpdateVisitor();
            var procs = new ProcSampler();
            var gpu = new GpuProcSampler();

            while (!ParentGone())
            {
                var sb = new StringBuilder();
                try
                {
                    computer.Accept(visitor);
                    foreach (IHardware hw in computer.Hardware) Dump(hw, sb);
                }
                catch (Exception e) { sb.Append("ERR|").Append(Clean(e.Message)).Append('\n'); }

                Dictionary<int, double> gpuByPid = new Dictionary<int, double>();
                double gpuTotal = -1;
                try { gpu.Sample(out gpuByPid, out gpuTotal); } catch { }
                try { procs.Sample(gpuByPid, sb); } catch { }
                if (gpuTotal >= 0) sb.Append("G|").Append(F(gpuTotal)).Append('\n');
                sb.Append("END\n");

                try
                {
                    Console.Out.Write(sb.ToString());
                    Console.Out.Flush();
                }
                catch { break; } // the parent closed the pipe

                Thread.Sleep(1000);
            }
            try { computer.Close(); } catch { }
            return 0;
        }
    }
}
