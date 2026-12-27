#!/bin/sh
case " $* " in *' -c '*) ;; *) exec clang "$@" ;; esac
while [ "$1" != -o ]; do shift; done
: >"$2"
