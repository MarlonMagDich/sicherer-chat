// Linux only: Debian's swiftlang ships libswiftObservation without swift::threading::fatal.
#include <cstdio>
#include <cstdlib>
namespace swift { namespace threading {
[[noreturn]] void fatal(const char *meldung, ...) { std::fputs(meldung, stderr); std::abort(); }
} }
