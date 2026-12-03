if exists('b:did_ftplugin')
  finish
endif
let b:did_ftplugin = 1

setlocal commentstring=//\ %s
setlocal comments=sO:*\ -,mO:*\ \ ,exO:*/,s1:/*,mb:*,ex:*/,://
setlocal tabstop=4 shiftwidth=4 softtabstop=4 expandtab
setlocal cindent cinoptions=l1,g0,(0,w1,W4
setlocal formatoptions-=t formatoptions+=croql

let b:undo_ftplugin = 'setlocal commentstring< comments< tabstop< shiftwidth< softtabstop< expandtab< cindent< cinoptions< formatoptions<'
