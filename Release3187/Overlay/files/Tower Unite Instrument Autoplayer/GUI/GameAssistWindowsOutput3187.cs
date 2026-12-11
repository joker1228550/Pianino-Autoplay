using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using Tower_Unite_Instrument_Autoplayer.Core;
using Utilities;
using WindowsInput.Native;

namespace Tower_Unite_Instrument_Autoplayer.GUI
{
    // Use the application's existing Windows keyboard sink. This is not a
    // target-specific delivery guarantee: Windows can change focus between a
    // final guard and SendInput. Never bypass Windows or game input policy.
    internal sealed class GameAssistWindowsOutput3187 : IGameAssistOutput3187
    {
        private readonly GlobalKeyboardHook hook;
        private readonly int epoch;
        private readonly IKeyboardSink sink;
        private readonly PianoManualOverlayTarget31710 target;
        private readonly HashSet<int> synthetic=new HashSet<int>();
        private int[] publishedOwned=new int[0];
        internal GameAssistWindowsOutput3187(GlobalKeyboardHook hook,IKeyboardSink sink,PianoManualOverlayTarget31710 target)
        {
            this.hook=hook??throw new ArgumentNullException(nameof(hook));
            this.sink=sink??throw new ArgumentNullException(nameof(sink));
            this.target=target??throw new ArgumentNullException(nameof(target));
            epoch=hook.PhysicalEpoch3187;
            if(target.Handle==IntPtr.Zero||target.ProcessId==0||target.ThreadId==0||hook.CapturePhysicalKeys3187(epoch)==null)
                throw new InvalidOperationException("Окно или наблюдение за физической клавиатурой недоступно.");
        }
        internal PianoManualOverlayTarget31710 Target {get{return target;}}
        private static bool Piano(int k){return k>=0x30&&k<=0x39||k>=0x41&&k<=0x5A;}
        private static bool Shift(int k){return k==0x10||k==0xA0||k==0xA1;}
        private static bool Other(int k){return k==0x11||k==0x12||k>=0xA2&&k<=0xA5||k==0x5B||k==0x5C;}
        private static bool Held(int[] keys,int k){return Shift(k)?keys.Any(Shift):keys.Contains(k);}
        public GameAssistTargetState3187 Read()
        {
            var s=PianoManualOverlayNative31710.ReadTarget(target);
            int[] keys=hook.CapturePhysicalKeys3187(epoch);
            return new GameAssistTargetState3187(target.Handle.ToInt64(),target.ProcessId,s.Exists&&s.Visible&&!s.Minimized,
                s.Foreground==target.Handle,keys!=null,keys);
        }
        internal bool PhysicalEdgeCollision(int key)
        {
            // Callback-safe immutable snapshot, no locks, no SendInput call.
            int[] owned=Volatile.Read(ref publishedOwned);
            return owned.Length>0&&(owned.Contains(key)||Shift(key)||Other(key)||
                owned.Contains(GameAssistKeyboardPlan3187.ShiftKey)&&Piano(key));
        }
        public GameAssistSendResult3187 Send(long window,uint process,int key,bool down)
        {
            if(window!=target.Handle.ToInt64()||process!=target.ProcessId||
                !(Piano(key)||key==GameAssistKeyboardPlan3187.ShiftKey))return GameAssistSendResult3187.Rejected;
            var s=Read();var held=s.PhysicalKeys;
            if(!s.Valid||!s.Foreground||!s.PhysicalStateKnown||Held(held,key))return GameAssistSendResult3187.Rejected;
            if(down&&(synthetic.Contains(key)||held.Any(Shift)||held.Any(Other)||
                synthetic.Any(k=>Held(held,k))||
                (Shift(key)||synthetic.Contains(GameAssistKeyboardPlan3187.ShiftKey))&&held.Any(Piano)))
                return GameAssistSendResult3187.Rejected;
            if(!down&&!synthetic.Contains(key))return GameAssistSendResult3187.Rejected;
            // Publish possible ownership before the native call so a real
            // physical edge during an ambiguous send also trips the guard.
            if(down){synthetic.Add(key);Volatile.Write(ref publishedOwned,synthetic.ToArray());}
            try
            {
                if(down)sink.KeyDown((VirtualKeyCode)key);else sink.KeyUp((VirtualKeyCode)key);
                if(!down){synthetic.Remove(key);Volatile.Write(ref publishedOwned,synthetic.ToArray());}
                return GameAssistSendResult3187.Sent;
            }
            catch(Exception){return GameAssistSendResult3187.Unknown;}
        }
    }
}
