#!/bin/sh
# The Apple C compiler of a lint that links nothing: a compile writes an empty object, and clang answers cc-rs's probes.
case " $* " in *' -c '*) ;; *) exec clang "$@" ;; esac
while [ "$1" != -o ]; do shift; done
: >"$2"
