using System;
using System.Threading;
using System.Threading.Tasks;

namespace Caliburn
{
    /// <summary>Runs work on the window's thread, where windows and browser views have to live.</summary>
    public static class OnUi
    {
        public static SynchronizationContext Context;

        public static Task<T> Run<T>(Func<Task<T>> work)
        {
            var done = new TaskCompletionSource<T>();

            Context.Post(async _ =>
            {
                try { done.SetResult(await work()); }
                catch (OperationCanceledException) { done.SetCanceled(); }
                catch (Exception error) { done.SetException(error); }
            }, null);

            return done.Task;
        }

        public static Task Run(Func<Task> work) => Run(async () => { await work(); return true; });
        public static Task<T> Run<T>(Func<T> work) => Run(() => Task.FromResult(work()));
        public static Task Run(Action work) => Run(() => { work(); return Task.FromResult(true); });
    }
}
